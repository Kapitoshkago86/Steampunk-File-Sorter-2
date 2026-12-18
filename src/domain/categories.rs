use crate::domain::entities::CategoryId;

/// Isolated staging directory created during full archive rebuilds (Rule #1).
pub const TEMP_REBUILD_DIR_NAME: &str = "_НОВАЯ_СОРТИРОВКА_TMP";

/// Archive folder where empty (0-byte) or structurally corrupted/unreadable files are isolated.
pub const BROKEN_FILES_DIR_NAME: &str = "⚠️ Битые файлы";

/// Camera sidecar extensions transferred alongside parent media files.
pub const CAMERA_SIDECAR_EXTS: &[&str] = &["moi", "thm", "ctg", "xmp"];

/// Returns `true` if `ext` is a camera sidecar extension.
#[must_use]
pub fn is_camera_sidecar_ext(ext: &str) -> bool {
    CAMERA_SIDECAR_EXTS
        .iter()
        .any(|s| s.eq_ignore_ascii_case(ext.trim().trim_start_matches('.')))
}

/// Directories always skipped during scanning (case-insensitive on Windows).
pub const SKIP_DIRS: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "__pycache__",
    ".cache",
    ".trash",
    "$recycle.bin",
    "system volume information",
    "windows",
    "program files",
    "program files (x86)",
    "_backup",
    "_backup_dupes",
    "_новая_сортировка_tmp",
];

/// Filenames always skipped during scanning.
pub const SKIP_FILES: &[&str] = &[".ds_store", "thumbs.db", "desktop.ini"];

/// Minimum plausible year supported for 40-year personal archives.
pub const MIN_ARCHIVE_YEAR: i32 = 1980;

/// Russian nominative month names for archive folders (`01 — Январь` .. `12 — Декабрь`).
pub const NOMINATIVE_MONTHS: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];

/// Returns the formatted month folder name (`01 — Январь` .. `12 — Декабрь`) for a 1-based month (`1..=12`).
#[must_use]
pub fn month_folder_name(month: u32) -> String {
    let name = NOMINATIVE_MONTHS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Неизвестно");
    format!("{month:02} — {name}")
}

/// Russian genitive month names for media sorting (`<MM>_<Month>`).
pub const GENITIVE_MONTHS: [&str; 12] = [
    "Января",
    "Февраля",
    "Марта",
    "Апреля",
    "Мая",
    "Июня",
    "Июля",
    "Августа",
    "Сентября",
    "Октября",
    "Ноября",
    "Декабря",
];

/// Returns the Russian genitive month name for a 1-based month (`1..=12`).
#[must_use]
pub fn genitive_month(month: u32) -> &'static str {
    GENITIVE_MONTHS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Неизвестно")
}

/// Looks up special extensionless or dot-filenames (case-insensitive).
#[must_use]
pub fn lookup_special_filename(lower_name: &str) -> Option<(CategoryId, &'static str)> {
    match lower_name {
        "dockerfile" | "makefile" | "gnumakefile" | "cmakelists.txt" | "gemfile"
        | "rakefile" | "procfile" | "vagrantfile" | "jenkinsfile" | "justfile" | ".gitignore"
        | ".dockerignore" | ".editorconfig" | ".env" | "cargo.toml" | "cargo.lock" => {
            Some((CategoryId::Code, "Конфигурация и сборка"))
        }
        "readme" | "readme.md" | "license" | "licence" | "copying" | "changelog"
        | "authors" | "contributing" => Some((CategoryId::Documents, "Текстовые документы")),
        "hosts" => Some((CategoryId::Documents, "Конфиги и логи")),
        _ => None,
    }
}

/// Looks up category & subcategory by lowercase extension (without leading dot).
/// Supports compound extensions (`tar.gz`, `fb2.zip`, `d.ts`, etc.).
#[must_use]
pub fn lookup_extension(lower_ext: &str) -> Option<(CategoryId, &'static str)> {
    match lower_ext {
        // Raster photo
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "apng" | "gif" | "bmp" | "dib" | "tiff"
        | "tif" | "webp" | "heic" | "heif" | "avif" | "jxl" | "ico" | "icns" | "cur"
        | "ani" | "qoi" | "bpg" | "flif" | "fpx" | "jp2" | "j2k" | "jpx" | "tga" | "pcx"
        | "dds" | "hdr" | "exr" | "pbm" | "pgm" | "ppm" | "pnm" | "mpo" | "jps" | "pcd"
        | "thm" => {
            Some((CategoryId::PhotoVideo, "Фотографии"))
        }
        // RAW photo
        "cr2" | "cr3" | "crw" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "raf" | "raw"
        | "rw2" | "rwl" | "dng" | "orf" | "x3f" | "erf" | "pef" | "srw" | "mrw" | "dcr"
        | "kdc" | "3fr" | "mos" | "iiq" | "mef" | "mdc" | "fff" | "bay" | "cap" | "eip"
        | "gpr" | "pxn" | "rwz" => Some((CategoryId::PhotoVideo, "RAW-фото")),
        // Vector & light graphics
        "psd" | "psb" | "xcf" | "svg" | "svgz" | "ai" | "eps" | "cdr" | "sketch" | "wmf"
        | "emf" => Some((CategoryId::PhotoVideo, "Графика и вектор")),
        // Video (including vintage MiniDV / DVD / camcorder formats)
        "mp4" | "m4v" | "mp4v" | "avi" | "mkv" | "mk3d" | "mov" | "qt" | "wmv" | "flv"
        | "f4v" | "webm" | "3gp" | "3gpp" | "3g2" | "3gpp2" | "mts" | "m2ts" | "m2t"
        | "mxf" | "vob" | "mpeg" | "mpg" | "mpe" | "m1v" | "m2v" | "asf" | "rm"
        | "rmvb" | "ogv" | "ogm" | "dv" | "swf" | "divx" | "xvid" | "hevc" | "h264"
        | "h265" | "av1" | "tod" | "mjpeg" | "mjpg" | "braw" | "r3d" | "ari" | "prores"
        | "gifv" | "insv" | "insp" | "lrf" | "wtv" | "dvr-ms" | "y4m" | "ivf" | "nut"
        | "ifo" | "bup" | "vro" | "dif" | "trp" | "tp" | "rec" | "amv" | "nsv" | "svi"
        | "mpv" | "moi" | "ctg" => Some((CategoryId::PhotoVideo, "Видео")),

        // Text documents
        "txt" | "text" | "rtf" | "doc" | "docx" | "docm" | "dot" | "dotx" | "odt" | "fodt"
        | "pages" | "md" | "markdown" | "rst" | "adoc" | "tex" | "latex" | "bib" | "wpd"
        | "wps" | "wri" | "abw" | "sxw" | "one" | "onetoc2" | "pub" | "eml" | "msg"
        | "vcf" | "ics" | "chm" | "log" | "ini" | "cfg" | "conf" => {
            Some((CategoryId::Documents, "Текстовые документы"))
        }
        // Tables
        "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" | "fods" | "sxc" | "numbers" | "csv"
        | "tsv" => Some((CategoryId::Documents, "Таблицы")),
        // Presentations
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "fodp" | "sxi" | "odg" | "odf"
        | "key" | "vsd" | "vsdx" | "mpp" => Some((CategoryId::Documents, "Презентации")),
        // PDF
        "pdf" | "xps" | "oxps" => Some((CategoryId::Documents, "PDF")),
        // E-books
        "djvu" | "epub" | "fb2" | "fb2.zip" | "mobi" | "azw" | "azw3" | "azw4" | "kfx"
        | "cbr" | "cbz" | "cb7" | "cbt" | "lit" | "pdb" | "opf" | "ncx" | "acsm" => {
            Some((CategoryId::Documents, "Электронные книги"))
        }
        // Design
        "fig" | "xd" | "afphoto" | "afdesign" | "afpub" | "kra" | "clip" | "procreate"
        | "ase" | "aseprite" | "indd" | "idml" => {
            Some((CategoryId::Documents, "Дизайн и макеты"))
        }
        // 3D & CAD
        "blend" | "blend1" | "fbx" | "obj" | "mtl" | "stl" | "3ds" | "dae" | "gltf"
        | "glb" | "usd" | "usda" | "usdc" | "usdz" | "abc" | "ply" | "step" | "stp"
        | "iges" | "igs" | "dwg" | "dxf" | "skp" | "c4d" | "max" | "ma" | "mb" | "zpr"
        | "ztl" | "3mf" | "fcstd" | "sldprt" | "sldasm" => {
            Some((CategoryId::Documents, "3D и CAD"))
        }
        // Fonts
        "ttf" | "otf" | "woff" | "woff2" | "fon" | "eot" => {
            Some((CategoryId::Documents, "Шрифты"))
        }
        // Databases
        "sqlite" | "sqlite3" | "db" | "mdb" | "accdb" | "dbf" | "parquet" | "feather"
        | "avro" | "sav" | "dta" => Some((CategoryId::Documents, "Базы данных")),
        // Subtitles
        "srt" | "ass" | "ssa" | "vtt" | "sub" | "idx" => {
            Some((CategoryId::Documents, "Субтитры"))
        }
        // Video editing projects
        "prproj" | "aep" | "drp" | "veg" | "kdenlive" => {
            Some((CategoryId::Documents, "Проекты монтажа"))
        }
        // Data & certificates
        "xml" | "json" | "yaml" | "yml" | "toml" | "p7s" | "sig" | "cer" | "crt" | "pem"
        | "pfx" | "p12" | "torrent" => Some((CategoryId::Documents, "Данные и сертификаты")),

        // Audio: music
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "oga" | "m4a" | "m4b" | "m4p" | "m4r"
        | "opus" | "ape" | "tta" | "alac" | "wma" | "ac3" | "eac3" | "dts" | "ac4" | "mp2"
        | "mp1" | "mpa" | "ra" | "ram" | "wv" | "aiff" | "aif" | "aifc" | "caf" | "au"
        | "snd" | "spx" | "tak" | "shn" | "dsf" | "dff" | "mka" | "weba" | "amr" | "awb"
        | "gsm" | "voc" | "8svx" | "mpc" | "ofr" | "ofs" => {
            Some((CategoryId::Audio, "Музыка"))
        }
        // Audio: DAW & playlists
        "mid" | "midi" | "rmi" | "kar" | "mod" | "s3m" | "xm" | "it" | "flp" | "als"
        | "logicx" | "ptx" | "rpp" | "cpr" | "aup" | "aup3" | "sf2" | "sfz" | "nki"
        | "vst" | "vst3" | "gp" | "gp5" | "gpx" | "musicxml" | "mxl" | "m3u" | "m3u8"
        | "pls" | "cue" => Some((CategoryId::Audio, "Звуковые проекты и плейлисты")),

        // Disk images
        "iso" | "img" | "nrg" | "mdf" | "mds" | "ccd" | "isz" | "daa" | "uif" | "vhd"
        | "vhdx" | "vmdk" | "vdi" | "qcow2" | "ova" | "ovf" | "wim" | "esd" => {
            Some((CategoryId::Archives, "Образы дисков"))
        }
        // Archives
        "zip" | "zipx" | "rar" | "rar5" | "r00" | "r01" | "z01" | "7z" | "tar" | "gz"
        | "bz2" | "bz" | "tbz" | "taz" | "xz" | "zst" | "lz4" | "br" | "cab" | "arj"
        | "lz" | "lzma" | "lzo" | "cpio" | "tgz" | "tbz2" | "tlz" | "txz" | "tzst"
        | "tar.gz" | "tar.bz2" | "tar.xz" | "tar.zst" | "lzh" | "lha" | "ace" | "arc"
        | "zoo" | "nupkg" | "whl" | "egg" | "gem" | "vsix" => {
            Some((CategoryId::Archives, "Архивы"))
        }

        // Firmware & ROMs
        "hex" | "elf" | "uf2" | "rom" | "nes" | "sfc" | "smc" | "gba" | "nds" | "nsp"
        | "xci" | "cia" | "wad" | "pk3" | "pak" | "vpk" => {
            Some((CategoryId::Programs, "Прошивки и образы"))
        }
        // Installers & executables
        "exe" | "msi" | "apk" | "aab" | "xapk" | "ipa" | "deb" | "rpm" | "dmg" | "pkg"
        | "appimage" | "snap" | "flatpak" | "run" | "jar" | "war" | "air" | "msu"
        | "msp" | "msix" | "appx" | "crx" | "xpi" | "sys" | "dll" | "scr" | "cpl"
        | "ocx" | "drv" | "so" | "dylib" | "lib" | "lnk" | "url" => {
            Some((CategoryId::Programs, "Инсталляторы"))
        }

        // Code: web
        "html" | "htm" | "xhtml" | "vue" | "svelte" | "astro" | "ejs" | "twig" | "pug" => {
            Some((CategoryId::Code, "Веб"))
        }
        // Code: styles
        "css" | "scss" | "sass" | "less" | "styl" | "qss" => {
            Some((CategoryId::Code, "Стили"))
        }
        // Code: config & build
        "env" | "gitignore" | "dockerignore" | "editorconfig" | "lock" | "cmake" | "mk"
        | "ninja" | "bzl" | "bazel" | "ui" | "qrc" | "resx" | "csproj" | "sln"
        | "vcxproj" | "pbxproj" | "plist" | "reg" | "inf" | "desktop" | "service" => {
            Some((CategoryId::Code, "Конфигурация и сборка"))
        }
        // Code: source
        "py" | "pyw" | "pyi" | "pyx" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx"
        | "d.ts" | "java" | "cpp" | "cc" | "cxx" | "c" | "h" | "hpp" | "hxx" | "cs"
        | "go" | "rs" | "php" | "phtml" | "rb" | "swift" | "kt" | "kts" | "m" | "mm"
        | "pl" | "pm" | "r" | "rmd" | "sql" | "sh" | "bash" | "zsh" | "fish" | "ps1"
        | "psm1" | "psd1" | "bat" | "cmd" | "vbs" | "lua" | "jl" | "dart" | "scala"
        | "clj" | "cljs" | "ex" | "exs" | "erl" | "hrl" | "fs" | "fsx" | "nim" | "zig"
        | "groovy" | "gradle" | "coffee" | "tf" | "hcl" | "proto" | "graphql" | "gql"
        | "nix" | "glsl" | "hlsl" | "wgsl" | "vert" | "frag" | "sol" | "vy" | "asm"
        | "s" | "f90" | "f95" | "cob" | "pas" | "dpr" | "vb" | "bas" | "awk" | "sed"
        | "ipynb" | "qmd" => Some((CategoryId::Code, "Исходный код")),

        _ => None,
    }
}

/// Maps a detected MIME type to `(CategoryId, subcategory)`.
#[must_use]
pub fn lookup_mime(mime: &str) -> Option<(CategoryId, &'static str)> {
    let lower = mime.trim().to_ascii_lowercase();
    match lower.as_str() {
        "image/vnd.adobe.photoshop" | "image/svg+xml" => {
            Some((CategoryId::PhotoVideo, "Графика и вектор"))
        }
        "image/vnd.djvu" => Some((CategoryId::Documents, "Электронные книги")),
        "application/pdf" => Some((CategoryId::Documents, "PDF")),
        "application/epub+zip" => Some((CategoryId::Documents, "Электронные книги")),
        "application/msword"
        | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        | "application/vnd.oasis.opendocument.text"
        | "text/rtf"
        | "text/markdown"
        | "text/plain" => Some((CategoryId::Documents, "Текстовые документы")),
        "application/vnd.ms-excel"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        | "application/vnd.oasis.opendocument.spreadsheet"
        | "text/csv" => Some((CategoryId::Documents, "Таблицы")),
        "application/vnd.ms-powerpoint"
        | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        | "application/vnd.oasis.opendocument.presentation" => {
            Some((CategoryId::Documents, "Презентации"))
        }
        "application/x-sqlite3" => Some((CategoryId::Documents, "Базы данных")),
        "application/x-blender" | "model/gltf-binary" => {
            Some((CategoryId::Documents, "3D и CAD"))
        }
        "application/json" | "application/xml" | "application/x-bittorrent" => {
            Some((CategoryId::Documents, "Данные и сертификаты"))
        }
        "audio/midi" => Some((CategoryId::Audio, "Звуковые проекты и плейлисты")),
        "application/zip"
        | "application/x-rar-compressed"
        | "application/x-7z-compressed"
        | "application/x-tar"
        | "application/gzip"
        | "application/x-bzip2"
        | "application/x-xz"
        | "application/zstd"
        | "application/x-lz4" => Some((CategoryId::Archives, "Архивы")),
        "application/vnd.microsoft.portable-executable"
        | "application/x-msdownload"
        | "application/x-executable"
        | "application/x-elf"
        | "application/x-msi"
        | "application/vnd.android.package-archive"
        | "application/java-archive" => Some((CategoryId::Programs, "Инсталляторы")),
        "text/html" => Some((CategoryId::Code, "Веб")),
        "text/css" => Some((CategoryId::Code, "Стили")),
        "text/x-python" | "text/javascript" => Some((CategoryId::Code, "Исходный код")),
        _ => {
            if lower.starts_with("image/") {
                Some((CategoryId::PhotoVideo, "Фотографии"))
            } else if lower.starts_with("video/") {
                Some((CategoryId::PhotoVideo, "Видео"))
            } else if lower.starts_with("audio/") {
                Some((CategoryId::Audio, "Музыка"))
            } else if lower.starts_with("font/") {
                Some((CategoryId::Documents, "Шрифты"))
            } else if lower.starts_with("model/") {
                Some((CategoryId::Documents, "3D и CAD"))
            } else if lower.starts_with("text/") {
                Some((CategoryId::Documents, "Текстовые документы"))
            } else {
                None
            }
        }
    }
}
