fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Steampunk File Sorter 2");
        res.set("FileDescription", "Steampunk File Sorter 2 — Механический Сортировщик Файлов 2");
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource compile failed: {err}");
        }
    }
}
