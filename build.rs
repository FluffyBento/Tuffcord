fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("build/icon.ico");
        let _ = res.compile();
    }
}
