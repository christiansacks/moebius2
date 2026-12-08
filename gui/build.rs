//! Embeds the application icon in the Windows executable.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../packaging/icons/icon.ico");
        res.set("ProductName", "Moebius²");
        res.set("FileDescription", "Moebius² ANSI and ASCII art editor");
        res.compile().expect("could not embed the Windows icon");
    }
}
