use crate::domain::entities::{AppSettings, HardwareInfo};
use crate::infrastructure::local_ai::{
    ChatMessage, DiscoveredModel, GnomeLiveSnapshot, build_system_prompt, discover_local_models,
    pick_recommended_model, query_local_ai,
};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const MAX_HISTORY_MESSAGES: usize = 8;

/// Result emitted when a background local-AI request finishes.
pub struct AiReplyOutcome {
    pub title: String,
    pub result: Result<String, String>,
    pub user_prompt: String,
}

/// Non-blocking bridge between the egui Gnome bubble and background local-LLM workers.
#[derive(Default)]
pub struct GnomeAiBridge {
    pub discovered: Vec<DiscoveredModel>,
    pub discovery_done: bool,
    pub discovering: bool,
    pub thinking: bool,
    pub last_status: String,
    pub pinned_reply: bool,

    history: Vec<ChatMessage>,
    discovery_rx: Option<Receiver<Vec<DiscoveredModel>>>,
    reply_rx: Option<Receiver<AiReplyOutcome>>,
}

impl GnomeAiBridge {
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.discovering || self.thinking
    }

    #[must_use]
    pub fn active_model(&self, configured_id: &str, configured_endpoint: &str) -> Option<&DiscoveredModel> {
        let id = configured_id.trim();
        if !id.is_empty() {
            let ep = configured_endpoint.trim().trim_end_matches('/');
            if let Some(m) = self
                .discovered
                .iter()
                .find(|m| m.model_id == id && (ep.is_empty() || m.endpoint == ep))
            {
                return Some(m);
            }
            if let Some(m) = self.discovered.iter().find(|m| m.model_id == id) {
                return Some(m);
            }
        }
        pick_recommended_model(&self.discovered)
    }

    /// Starts background probing of local LLM servers (Ollama / LM Studio / llama-server).
    pub fn trigger_discovery(&mut self, preferred_endpoint: String) {
        if self.discovering {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.discovery_rx = Some(rx);
        self.discovering = true;
        self.last_status = "Поиск локальных нейросетей...".to_owned();
        thread::spawn(move || {
            let found = discover_local_models(&preferred_endpoint);
            let _ = tx.send(found);
        });
    }

    /// Starts a background chat completion request with live PC telemetry and app settings.
    #[allow(clippy::too_many_arguments)]
    pub fn ask(
        &mut self,
        target: DiscoveredModel,
        hw: HardwareInfo,
        settings: AppSettings,
        snap: GnomeLiveSnapshot,
        question: String,
        display_title: String,
    ) {
        if self.thinking {
            return;
        }
        let system_prompt = build_system_prompt(&hw, &settings, &snap);
        let history = self.history.clone();
        let (tx, rx) = mpsc::channel();
        self.reply_rx = Some(rx);
        self.thinking = true;
        self.pinned_reply = true;
        self.last_status = format!("Думает {}...", target.model_id);
        let q_clone = question.clone();

        thread::spawn(move || {
            let result = query_local_ai(&target, &system_prompt, &history, &q_clone);
            let _ = tx.send(AiReplyOutcome {
                title: display_title,
                result,
                user_prompt: q_clone,
            });
        });
    }

    /// Polls background channels without blocking the UI thread.
    /// Returns `(discovery_finished, Option<AiReplyOutcome>)`.
    pub fn poll(&mut self) -> (bool, Option<AiReplyOutcome>) {
        let mut discovery_finished = false;
        if let Some(rx) = &self.discovery_rx {
            match rx.try_recv() {
                Ok(found) => {
                    self.discovery_rx = None;
                    self.discovering = false;
                    self.discovery_done = true;
                    discovery_finished = true;
                    let count = found.len();
                    self.discovered = found;
                    self.last_status = if count == 0 {
                        "Локальные нейросети не найдены".to_owned()
                    } else {
                        format!("Найдено моделей: {count}")
                    };
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.discovery_rx = None;
                    self.discovering = false;
                    self.discovery_done = true;
                    discovery_finished = true;
                    self.last_status = "Поиск завершился без ответа".to_owned();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        let mut reply_outcome = None;
        if let Some(rx) = &self.reply_rx {
            match rx.try_recv() {
                Ok(outcome) => {
                    self.reply_rx = None;
                    self.thinking = false;
                    match &outcome.result {
                        Ok(answer) => {
                            self.history.push(ChatMessage {
                                role: "user".to_owned(),
                                content: outcome.user_prompt.clone(),
                            });
                            self.history.push(ChatMessage {
                                role: "assistant".to_owned(),
                                content: answer.clone(),
                            });
                            if self.history.len() > MAX_HISTORY_MESSAGES {
                                let drain = self.history.len() - MAX_HISTORY_MESSAGES;
                                self.history.drain(0..drain);
                            }
                            self.last_status = "Готово".to_owned();
                        }
                        Err(_) => {
                            self.last_status = "Ошибка связи с моделью".to_owned();
                        }
                    }
                    reply_outcome = Some(outcome);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.reply_rx = None;
                    self.thinking = false;
                    self.last_status = "Поток ИИ прервался".to_owned();
                    reply_outcome = Some(AiReplyOutcome {
                        title: "Ошибка ИИ-Гнома".to_owned(),
                        result: Err("Фоновый поток нейросети неожиданно завершился.".to_owned()),
                        user_prompt: String::new(),
                    });
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        (discovery_finished, reply_outcome)
    }

    pub fn clear_chat(&mut self) {
        self.history.clear();
        self.pinned_reply = false;
    }
}
