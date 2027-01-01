fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set("CompanyName", "Parsa Aghabik Zadeh");
        res.set("ProductName", "iTzParsa ASR");
        res.set("FileDescription", "iTzParsa ASR — offline Persian & English dictation");
        res.set("LegalCopyright", "Copyright (c) 2027 Parsa Aghabik Zadeh — https://iparsa.in");
        res.set("OriginalFilename", "itzparsa-asr.exe");
        let _ = res.compile();
    }
}
