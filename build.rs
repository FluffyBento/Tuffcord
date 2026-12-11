fn main() {
    #[cfg(target_os = "linux")]
    {
        // Locate libcef.so and sibling Chromium libraries next to the binary
        println!("cargo::rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }

    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("build/icon.ico");
        let _ = res.compile();
    }
}
