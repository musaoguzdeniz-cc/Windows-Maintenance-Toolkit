#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Safe,
    Caution,
    Restart,
}

#[derive(Clone, Copy)]
pub struct ToolSpec {
    pub id: &'static str,
    pub category: &'static str,
    pub risk: Risk,
    pub name_en: &'static str,
    pub name_tr: &'static str,
    pub description_en: &'static str,
    pub description_tr: &'static str,
    pub preview: &'static str,
}

impl ToolSpec {
    pub fn name(self, turkish: bool) -> &'static str {
        if turkish { self.name_tr } else { self.name_en }
    }

    pub fn description(self, turkish: bool) -> &'static str {
        if turkish {
            self.description_tr
        } else {
            self.description_en
        }
    }
}

macro_rules! tool {
    ($id:literal, $category:literal, $risk:ident, $en:literal, $tr:literal, $desc_en:literal, $desc_tr:literal, $preview:literal) => {
        ToolSpec {
            id: $id,
            category: $category,
            risk: Risk::$risk,
            name_en: $en,
            name_tr: $tr,
            description_en: $desc_en,
            description_tr: $desc_tr,
            preview: $preview,
        }
    };
}

pub const PAGES: &[&str] = &[
    "dashboard",
    "system_repair",
    "cleanup",
    "network",
    "optimization",
    "diagnostics",
    "security",
    "system_info",
    "startup_services",
    "windows_update",
    "recovery",
    "utilities",
    "logs",
    "settings",
    "about",
];

pub fn page_label(page: &str, turkish: bool) -> &'static str {
    let (en, tr) = match page {
        "dashboard" => ("Dashboard", "Gösterge Paneli"),
        "system_repair" => ("System Repair", "Sistem Onarımı"),
        "cleanup" => ("Cleanup", "Temizlik"),
        "network" => ("Network", "Ağ"),
        "optimization" => ("Optimization", "Optimizasyon"),
        "diagnostics" => ("Diagnostics", "Tanılama"),
        "security" => ("Security", "Güvenlik"),
        "system_info" => ("System Info", "Sistem Bilgisi"),
        "startup_services" => ("Startup & Services", "Başlangıç ve Hizmetler"),
        "windows_update" => ("Windows Update", "Windows Update"),
        "recovery" => ("Restore & Recovery", "Geri Yükleme ve Kurtarma"),
        "utilities" => ("Utilities / Scheduler", "Araçlar / Zamanlayıcı"),
        "logs" => ("Logs", "Günlükler"),
        "settings" => ("Settings", "Ayarlar"),
        "about" => ("About", "Hakkında"),
        _ => ("Unknown", "Bilinmeyen"),
    };
    if turkish { tr } else { en }
}

pub fn label(key: &str, turkish: bool) -> &'static str {
    let (en, tr) = match key {
        "subtitle" => (
            "Windows command center for maintenance and diagnostics",
            "Windows bakım ve tanılama komuta merkezi",
        ),
        "ready" => ("Ready", "Hazır"),
        "running" => ("Running", "Çalışıyor"),
        "run" => ("RUN", "ÇALIŞTIR"),
        "activity" => ("ACTIVITY LOG", "ETKİNLİK GÜNLÜĞÜ"),
        "clear" => ("CLEAR LOG", "GÜNLÜĞÜ TEMİZLE"),
        "export" => ("EXPORT LOG", "GÜNLÜĞÜ DIŞA AKTAR"),
        "safe" => ("SAFE", "GÜVENLİ"),
        "caution" => ("CAUTION", "DİKKAT"),
        "restart" => ("RESTART REQUIRED", "YENİDEN BAŞLATMA GEREKLİ"),
        "loading" => (
            "Collecting live system information…",
            "Canlı sistem bilgileri toplanıyor…",
        ),
        "confirm" => (
            "This operation can change Windows configuration. Continue?",
            "Bu işlem Windows yapılandırmasını değiştirebilir. Devam edilsin mi?",
        ),
        "cancel" => ("CANCEL", "İPTAL"),
        "refresh" => ("REFRESH", "YENİLE"),
        "no_percent" => (
            "Health is based on real checks; no synthetic score is used.",
            "Sağlık durumu gerçek kontrollere dayanır; yapay puan kullanılmaz.",
        ),
        _ => ("", ""),
    };
    if turkish { tr } else { en }
}

pub fn risk_label(risk: Risk, turkish: bool) -> &'static str {
    match risk {
        Risk::Safe => label("safe", turkish),
        Risk::Caution => label("caution", turkish),
        Risk::Restart => label("restart", turkish),
    }
}

pub const TOOLS: &[ToolSpec] = &[
    tool!(
        "sfc",
        "system_repair",
        Safe,
        "SFC Scan",
        "SFC Taraması",
        "Checks and repairs protected Windows system files.",
        "Korunan Windows sistem dosyalarını kontrol edip onarır.",
        "sfc.exe /scannow"
    ),
    tool!(
        "dism_check",
        "system_repair",
        Safe,
        "DISM CheckHealth",
        "DISM CheckHealth",
        "Checks the component store for recorded corruption.",
        "Bileşen deposunda kayıtlı bozulmaları kontrol eder.",
        "dism.exe /Online /Cleanup-Image /CheckHealth"
    ),
    tool!(
        "dism_scan",
        "system_repair",
        Safe,
        "DISM ScanHealth",
        "DISM ScanHealth",
        "Scans the component store for corruption.",
        "Bileşen deposunu bozulmaya karşı tarar.",
        "dism.exe /Online /Cleanup-Image /ScanHealth"
    ),
    tool!(
        "dism_restore",
        "system_repair",
        Caution,
        "DISM RestoreHealth",
        "DISM RestoreHealth",
        "Repairs the component store; may use Windows Update.",
        "Bileşen deposunu onarır; Windows Update kullanabilir.",
        "dism.exe /Online /Cleanup-Image /RestoreHealth"
    ),
    tool!(
        "chkdsk",
        "diagnostics",
        Safe,
        "CHKDSK Online Scan",
        "CHKDSK Çevrimiçi Tarama",
        "Scans the system drive without scheduling an offline repair.",
        "Sistem sürücüsünü çevrimdışı onarım planlamadan tarar.",
        "chkdsk.exe C: /scan"
    ),
    tool!(
        "full_health",
        "diagnostics",
        Safe,
        "Full Health Check",
        "Tam Sağlık Denetimi",
        "Runs DISM, SFC and CHKDSK; reports actual outcomes.",
        "DISM, SFC ve CHKDSK çalıştırır; gerçek sonuçları raporlar.",
        "DISM CheckHealth → ScanHealth → SFC → CHKDSK"
    ),
    tool!(
        "temp_cleanup",
        "cleanup",
        Caution,
        "Temporary File Cleanup",
        "Geçici Dosya Temizliği",
        "Deletes eligible files in user and Windows temporary folders.",
        "Kullanıcı ve Windows geçici klasörlerindeki uygun dosyaları siler.",
        "TEMP and Windows\\Temp files"
    ),
    tool!(
        "disk_cleanup",
        "cleanup",
        Safe,
        "Disk Cleanup",
        "Disk Temizleme",
        "Opens the Windows Disk Cleanup utility.",
        "Windows Disk Temizleme aracını açar.",
        "cleanmgr.exe"
    ),
    tool!(
        "flush_dns",
        "network",
        Safe,
        "Flush DNS",
        "DNS Önbelleğini Temizle",
        "Flushes the local DNS resolver cache.",
        "Yerel DNS çözümleyici önbelleğini temizler.",
        "ipconfig.exe /flushdns"
    ),
    tool!(
        "winsock",
        "network",
        Restart,
        "Reset Winsock",
        "Winsock Sıfırla",
        "Resets the Winsock catalog; restart may be required.",
        "Winsock kataloğunu sıfırlar; yeniden başlatma gerekebilir.",
        "netsh.exe winsock reset"
    ),
    tool!(
        "ping",
        "network",
        Safe,
        "Internet Ping",
        "İnternet Ping",
        "Sends four ICMP probes to 1.1.1.1.",
        "1.1.1.1 adresine dört ICMP paketi gönderir.",
        "ping.exe -n 4 1.1.1.1"
    ),
    tool!(
        "trace",
        "network",
        Safe,
        "Traceroute",
        "Yol İzleme",
        "Traces up to twelve hops to 1.1.1.1.",
        "1.1.1.1 adresine en fazla on iki atlamayı izler.",
        "tracert.exe -d -h 12 1.1.1.1"
    ),
    tool!(
        "dns_test",
        "network",
        Safe,
        "DNS Test",
        "DNS Testi",
        "Looks up microsoft.com through the system resolver.",
        "Sistem DNS çözümleyicisiyle microsoft.com sorgular.",
        "nslookup.exe microsoft.com"
    ),
    tool!(
        "gateway",
        "network",
        Safe,
        "Gateway & Adapter Info",
        "Ağ Geçidi ve Bağdaştırıcı",
        "Shows all adapter and gateway configuration.",
        "Tüm bağdaştırıcı ve ağ geçidi yapılandırmasını gösterir.",
        "ipconfig.exe /all"
    ),
    tool!(
        "restore_point",
        "recovery",
        Caution,
        "Create Restore Point",
        "Geri Yükleme Noktası",
        "Requests a Windows system restore point.",
        "Windows sistem geri yükleme noktası oluşturmayı ister.",
        "Checkpoint-Computer"
    ),
    tool!(
        "startup_apps",
        "startup_services",
        Safe,
        "Startup Apps",
        "Başlangıç Uygulamaları",
        "Lists configured startup entries without changing them.",
        "Başlangıç girdilerini değiştirmeden listeler.",
        "Get-CimInstance Win32_StartupCommand"
    ),
    tool!(
        "services",
        "startup_services",
        Caution,
        "Services Console",
        "Hizmetler Konsolu",
        "Opens Windows Services for manual inspection.",
        "Windows Hizmetler konsolunu elle incelemek için açar.",
        "services.msc"
    ),
    tool!(
        "update_repair",
        "windows_update",
        Restart,
        "Windows Update Cache Repair",
        "Windows Update Önbellek Onarımı",
        "Stops update services, clears download cache, then restarts services.",
        "Güncelleme hizmetlerini durdurur, indirme önbelleğini temizler ve yeniden başlatır.",
        "net stop; SoftwareDistribution\\Download; net start"
    ),
    tool!(
        "update_settings",
        "windows_update",
        Safe,
        "Windows Update Settings",
        "Windows Update Ayarları",
        "Opens Windows Update settings.",
        "Windows Update ayarlarını açar.",
        "ms-settings:windowsupdate"
    ),
    tool!(
        "balanced_power",
        "optimization",
        Caution,
        "Balanced Power Plan",
        "Dengeli Güç Planı",
        "Activates the standard Windows Balanced power plan.",
        "Standart Windows Dengeli güç planını etkinleştirir.",
        "powercfg.exe /setactive 381b4222-f694-41f0-9685-ff5bb260df2e"
    ),
    tool!(
        "visual_effects",
        "optimization",
        Caution,
        "Visual Effects",
        "Görsel Efektler",
        "Opens Windows performance appearance settings.",
        "Windows performans ve görünüm ayarlarını açar.",
        "SystemPropertiesPerformance.exe"
    ),
    tool!(
        "event_viewer",
        "utilities",
        Safe,
        "Event Viewer",
        "Olay Görüntüleyicisi",
        "Opens Windows Event Viewer.",
        "Windows Olay Görüntüleyicisi'ni açar.",
        "eventvwr.msc"
    ),
    tool!(
        "task_manager",
        "utilities",
        Safe,
        "Task Manager",
        "Görev Yöneticisi",
        "Opens Task Manager.",
        "Görev Yöneticisi'ni açar.",
        "taskmgr.exe"
    ),
    tool!(
        "device_manager",
        "utilities",
        Safe,
        "Device Manager",
        "Aygıt Yöneticisi",
        "Opens Device Manager.",
        "Aygıt Yöneticisi'ni açar.",
        "devmgmt.msc"
    ),
    tool!(
        "task_scheduler",
        "utilities",
        Safe,
        "Task Scheduler",
        "Görev Zamanlayıcı",
        "Opens Task Scheduler.",
        "Görev Zamanlayıcı'yı açar.",
        "taskschd.msc"
    ),
    tool!(
        "defender",
        "security",
        Safe,
        "Windows Security",
        "Windows Güvenliği",
        "Opens Windows Security.",
        "Windows Güvenliği'ni açar.",
        "windowsdefender:"
    ),
    tool!(
        "firewall",
        "security",
        Safe,
        "Advanced Firewall",
        "Gelişmiş Güvenlik Duvarı",
        "Opens advanced firewall settings.",
        "Gelişmiş güvenlik duvarı ayarlarını açar.",
        "wf.msc"
    ),
    tool!(
        "system_information",
        "system_info",
        Safe,
        "System Information",
        "Sistem Bilgisi",
        "Opens the Windows System Information tool.",
        "Windows Sistem Bilgisi aracını açar.",
        "msinfo32.exe"
    ),
];

#[cfg(test)]
mod tests {
    use super::{PAGES, TOOLS};
    use std::collections::HashSet;

    #[test]
    fn every_tool_has_a_category_and_unique_id() {
        let mut seen = HashSet::new();
        for tool in TOOLS {
            assert!(PAGES.contains(&tool.category));
            assert!(seen.insert(tool.id));
        }
    }
}
