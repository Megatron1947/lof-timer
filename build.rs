fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        // 嵌入应用图标 (assets/icons/icon.ico)
        res.set_icon("assets/icons/icon.ico");
        // 注意: 不要在此处 set_manifest —— gpui-pre 的 windows-manifest 特性
        // (默认开启) 已通过 embed-resource 嵌入完整 manifest
        // (asInvoker + PerMonitorV2 DPI + SegmentHeap),
        // 再嵌一份会导致 MSVC 链接报 CVT1100 资源重复 / LNK1123。
        
        if let Err(e) = res.compile() {
            eprintln!("cargo:warning=Failed to compile Windows resources: {}", e);
        }
    }
}