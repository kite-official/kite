//! Curated Windows settings pages and built-in system tools.
//!
//! Every entry carries Chinese + English names and extra synonyms. Pinyin and
//! English word initials are derived automatically by `SearchItem`.

use crate::search::{Action, Category, SearchItem};

struct SettingRow {
    zh: &'static str,
    en: &'static str,
    uri: &'static str,
    glyph: &'static str,
    accent: u32,
    extra: &'static str,
}

const SETTINGS: &[SettingRow] = &[
    SettingRow { zh: "显示", en: "Display", uri: "ms-settings:display", glyph: "显", accent: 0x6C8CFF, extra: "屏幕,分辨率,亮度,缩放,夜间模式,monitor,screen,resolution,brightness,scale,hdr" },
    SettingRow { zh: "声音", en: "Sound", uri: "ms-settings:sound", glyph: "声", accent: 0x22C55E, extra: "音量,扬声器,输出,输入,volume,speaker,output,input,audio" },
    SettingRow { zh: "通知和操作", en: "Notifications & actions", uri: "ms-settings:notifications", glyph: "通", accent: 0xF59E0B, extra: "通知,勿扰,通知中心,notifications,quick actions" },
    SettingRow { zh: "专注助手", en: "Focus assist", uri: "ms-settings:quiethours", glyph: "专", accent: 0xA78BFA, extra: "勿扰,专注,静音通知,focus,quiet hours,do not disturb" },
    SettingRow { zh: "电源和睡眠", en: "Power & sleep", uri: "ms-settings:powersleep", glyph: "电", accent: 0xF97316, extra: "电源,睡眠,休眠,屏幕超时,power,sleep,hibernate,timeout" },
    SettingRow { zh: "电池", en: "Battery", uri: "ms-settings:batterysaver", glyph: "池", accent: 0x22C55E, extra: "电池,省电,电量,battery,saver" },
    SettingRow { zh: "存储", en: "Storage", uri: "ms-settings:storagesense", glyph: "存", accent: 0x38BDF8, extra: "磁盘空间,存储感知,清理,storage,disk,space,sense" },
    SettingRow { zh: "蓝牙和其他设备", en: "Bluetooth & devices", uri: "ms-settings:bluetooth", glyph: "蓝", accent: 0x3B82F6, extra: "蓝牙,设备,配对,bluetooth,devices,pair" },
    SettingRow { zh: "鼠标", en: "Mouse", uri: "ms-settings:mousetouchpad", glyph: "鼠", accent: 0x94A3B8, extra: "鼠标,指针,光标,滚轮,mouse,pointer,cursor" },
    SettingRow { zh: "触摸板", en: "Touchpad", uri: "ms-settings:devices-touchpad", glyph: "触", accent: 0x94A3B8, extra: "触摸板,手势,touchpad,gestures" },
    SettingRow { zh: "键盘和输入", en: "Typing", uri: "ms-settings:typing", glyph: "键", accent: 0x8B5CF6, extra: "键盘,输入法,拼写,打字,keyboard,input,typing,spell" },
    SettingRow { zh: "语言和区域", en: "Language & region", uri: "ms-settings:regionlanguage", glyph: "语", accent: 0xEC4899, extra: "语言,区域,中文,输入法,language,region,locale" },
    SettingRow { zh: "日期和时间", en: "Date & time", uri: "ms-settings:dateandtime", glyph: "时", accent: 0xF59E0B, extra: "日期,时间,时区,时钟,date,time,timezone,clock" },
    SettingRow { zh: "应用和功能", en: "Apps & features", uri: "ms-settings:appsfeatures", glyph: "应", accent: 0x6366F1, extra: "应用,卸载,软件,程序,apps,features,uninstall,programs,software" },
    SettingRow { zh: "默认应用", en: "Default apps", uri: "ms-settings:defaultapps", glyph: "默", accent: 0x6366F1, extra: "默认,浏览器,邮件,default,apps,browser,mail" },
    SettingRow { zh: "启动应用", en: "Startup apps", uri: "ms-settings:startupapps", glyph: "启", accent: 0x0EA5E9, extra: "开机启动,启动项,startup,boot" },
    SettingRow { zh: "可选功能", en: "Optional features", uri: "ms-settings:optionalfeatures", glyph: "选", accent: 0x0EA5E9, extra: "Windows功能,可选功能,optional,features" },
    SettingRow { zh: "账户信息", en: "Your account", uri: "ms-settings:yourinfo", glyph: "户", accent: 0xF43F5E, extra: "账户,用户,头像,account,user,profile" },
    SettingRow { zh: "登录选项", en: "Sign-in options", uri: "ms-settings:signinoptions", glyph: "登", accent: 0xF43F5E, extra: "登录,PIN,密码,指纹,sign in,password,hello" },
    SettingRow { zh: "Windows 更新", en: "Windows Update", uri: "ms-settings:windowsupdate", glyph: "更", accent: 0x3B82F6, extra: "更新,升级,补丁,update,upgrade,patch" },
    SettingRow { zh: "隐私和安全性", en: "Privacy & security", uri: "ms-settings:privacy", glyph: "隐", accent: 0x10B981, extra: "隐私,权限,安全,privacy,security,permissions" },
    SettingRow { zh: "摄像头", en: "Camera", uri: "ms-settings:privacy-webcam", glyph: "摄", accent: 0xEF4444, extra: "摄像头,相机,权限,camera,webcam" },
    SettingRow { zh: "麦克风", en: "Microphone", uri: "ms-settings:privacy-microphone", glyph: "麦", accent: 0xEF4444, extra: "麦克风,话筒,microphone,mic" },
    SettingRow { zh: "位置", en: "Location", uri: "ms-settings:privacy-location", glyph: "位", accent: 0x10B981, extra: "位置,定位,location,gps" },
    SettingRow { zh: "剪贴板", en: "Clipboard", uri: "ms-settings:clipboard", glyph: "剪", accent: 0x14B8A6, extra: "剪贴板,历史记录,同步,clipboard,history,sync" },
    SettingRow { zh: "多任务", en: "Multitasking", uri: "ms-settings:multitasking", glyph: "多", accent: 0x8B5CF6, extra: "多任务,虚拟桌面,贴靠,multitasking,snap,desktop" },
    SettingRow { zh: "投影到此电脑", en: "Projecting to this PC", uri: "ms-settings:project", glyph: "投", accent: 0x0EA5E9, extra: "投影,投屏,无线显示,projecting,wireless,display" },
    SettingRow { zh: "远程桌面", en: "Remote Desktop", uri: "ms-settings:remotedesktop", glyph: "远", accent: 0x0EA5E9, extra: "远程桌面,RDP,remote,desktop" },
    SettingRow { zh: "关于", en: "About", uri: "ms-settings:about", glyph: "关", accent: 0x64748B, extra: "关于,系统信息,版本,设备规格,about,system,info,version" },
    SettingRow { zh: "网络和 Internet", en: "Network & internet", uri: "ms-settings:network", glyph: "网", accent: 0x06B6D4, extra: "网络,互联网,状态,network,internet,status" },
    SettingRow { zh: "WLAN", en: "Wi-Fi", uri: "ms-settings:network-wifi", glyph: "无", accent: 0x06B6D4, extra: "WiFi,无线,网络,wlan,wireless,wifi" },
    SettingRow { zh: "以太网", en: "Ethernet", uri: "ms-settings:network-ethernet", glyph: "以", accent: 0x06B6D4, extra: "以太网,有线网络,ethernet,lan" },
    SettingRow { zh: "VPN", en: "VPN", uri: "ms-settings:network-vpn", glyph: "V", accent: 0x06B6D4, extra: "虚拟专用网络,vpn" },
    SettingRow { zh: "代理", en: "Proxy", uri: "ms-settings:network-proxy", glyph: "代", accent: 0x06B6D4, extra: "代理服务器,proxy" },
    SettingRow { zh: "飞行模式", en: "Airplane mode", uri: "ms-settings:network-airplanemode", glyph: "飞", accent: 0x0EA5E9, extra: "飞行模式,无线,airplane,mode" },
    SettingRow { zh: "移动热点", en: "Mobile hotspot", uri: "ms-settings:network-mobilehotspot", glyph: "热", accent: 0xF97316, extra: "热点,共享网络,hotspot,tethering" },
    SettingRow { zh: "数据使用量", en: "Data usage", uri: "ms-settings:datausage", glyph: "流", accent: 0x06B6D4, extra: "流量,数据用量,data,usage" },
    SettingRow { zh: "个性化", en: "Personalization", uri: "ms-settings:personalization", glyph: "个", accent: 0xEC4899, extra: "个性化,主题,壁纸,personalization,theme" },
    SettingRow { zh: "背景", en: "Background", uri: "ms-settings:personalization-background", glyph: "背", accent: 0xEC4899, extra: "壁纸,背景,图片,wallpaper,background" },
    SettingRow { zh: "颜色", en: "Colors", uri: "ms-settings:personalization-colors", glyph: "色", accent: 0xEC4899, extra: "颜色,主题色,深色模式,浅色模式,夜间模式,colors,dark,light,mode,accent" },
    SettingRow { zh: "锁屏界面", en: "Lock screen", uri: "ms-settings:lockscreen", glyph: "锁", accent: 0x8B5CF6, extra: "锁屏,屏幕保护,lock,screen" },
    SettingRow { zh: "主题", en: "Themes", uri: "ms-settings:themes", glyph: "主", accent: 0xEC4899, extra: "主题,壁纸,鼠标指针,themes" },
    SettingRow { zh: "任务栏", en: "Taskbar", uri: "ms-settings:taskbar", glyph: "栏", accent: 0x64748B, extra: "任务栏,开始菜单,系统托盘,taskbar" },
    SettingRow { zh: "字体", en: "Fonts", uri: "ms-settings:fonts", glyph: "字", accent: 0x64748B, extra: "字体,安装字体,fonts" },
    SettingRow { zh: "游戏", en: "Gaming", uri: "ms-settings:gaming-gamebar", glyph: "游", accent: 0x22C55E, extra: "游戏,游戏模式,Xbox,gaming,game mode,game bar" },
    SettingRow { zh: "打印机和扫描仪", en: "Printers & scanners", uri: "ms-settings:printers", glyph: "印", accent: 0xA78BFA, extra: "打印机,扫描仪,打印,printers,scanners,print" },
    SettingRow { zh: "Windows 安全中心", en: "Windows Security", uri: "ms-settings:windowsdefender", glyph: "盾", accent: 0x3B82F6, extra: "安全中心,防火墙,病毒,防护,defender,security,firewall,antivirus" },
    SettingRow { zh: "开发者选项", en: "For developers", uri: "ms-settings:developers", glyph: "开", accent: 0x8B5CF6, extra: "开发人员,开发者,调试,developers,dev mode" },
    SettingRow { zh: "恢复", en: "Recovery", uri: "ms-settings:recovery", glyph: "恢", accent: 0xF97316, extra: "恢复,重置,还原,高级启动,recovery,reset" },
    SettingRow { zh: "激活", en: "Activation", uri: "ms-settings:activation", glyph: "激", accent: 0x3B82F6, extra: "激活,许可证,产品密钥,activation,license,product key" },
    SettingRow { zh: "辅助功能", en: "Accessibility", uri: "ms-settings:easeofaccess", glyph: "辅", accent: 0x10B981, extra: "轻松使用,无障碍,辅助功能,ease of access,accessibility" },
    SettingRow { zh: "放大镜", en: "Magnifier", uri: "ms-settings:easeofaccess-magnifier", glyph: "放", accent: 0x10B981, extra: "放大镜,magnifier,zoom" },
    SettingRow { zh: "讲述人", en: "Narrator", uri: "ms-settings:easeofaccess-narrator", glyph: "讲", accent: 0x10B981, extra: "讲述人,屏幕朗读,narrator" },
    SettingRow { zh: "高对比度", en: "High contrast", uri: "ms-settings:easeofaccess-highcontrast", glyph: "高", accent: 0x10B981, extra: "高对比度,对比度,contrast" },
    SettingRow { zh: "语音", en: "Speech", uri: "ms-settings:speech", glyph: "音", accent: 0xEC4899, extra: "语音,识别,朗读,speech,voice,tts" },
    SettingRow { zh: "手机连接", en: "Phone Link", uri: "ms-settings:mobile-devices", glyph: "手", accent: 0xF43F5E, extra: "手机,连接,安卓,phone,link,mobile" },
    SettingRow { zh: "Windows 备份", en: "Windows Backup", uri: "ms-settings:backup", glyph: "备", accent: 0x0EA5E9, extra: "备份,还原,backup" },
    SettingRow { zh: "系统信息", en: "System Information", uri: "msinfo32.exe", glyph: "统", accent: 0x38BDF8, extra: "系统信息,硬件,配置,msinfo32,system,information,hardware" },
];

/// All `ms-settings:` pages plus a few control-panel applets.
pub fn settings_pages() -> Vec<SearchItem> {
    SETTINGS
        .iter()
        .map(|row| {
            SearchItem::new(
                format!("setting:{}", row.uri),
                row.zh,
                format!("系统设置 · {}", row.en),
                Category::Setting,
                row.glyph,
                row.accent,
                Action::OpenUri(row.uri.to_string()),
                &[row.en],
                &[row.extra],
            )
        })
        .collect()
}

struct ToolRow {
    id: &'static str,
    zh: &'static str,
    en: &'static str,
    glyph: &'static str,
    accent: u32,
    action: Action,
    extra: &'static str,
}

fn spawn(program: &str, args: &[&str]) -> Action {
    Action::Spawn {
        program: program.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
    }
}

/// Built-in utilities that ship with Windows. These complement Start Menu
/// shortcuts (which do not include many `.msc` consoles or shell folders).
pub fn system_tools() -> Vec<SearchItem> {
    let rows = vec![
        ToolRow { id: "tool:taskmgr", zh: "任务管理器", en: "Task Manager", glyph: "任", accent: 0xEF4444, action: spawn("taskmgr.exe", &[]), extra: "进程,性能,进程管理,process,performance" },
        ToolRow { id: "tool:control", zh: "控制面板", en: "Control Panel", glyph: "控", accent: 0x3B82F6, action: spawn("control.exe", &[]), extra: "控制面板,control,panel" },
        ToolRow { id: "tool:regedit", zh: "注册表编辑器", en: "Registry Editor", glyph: "注", accent: 0x38BDF8, action: spawn("regedit.exe", &[]), extra: "注册表,regedit,registry" },
        ToolRow { id: "tool:services", zh: "服务", en: "Services", glyph: "服", accent: 0x8B5CF6, action: Action::OpenUri("services.msc".into()), extra: "系统服务,services,msc" },
        ToolRow { id: "tool:devmgmt", zh: "设备管理器", en: "Device Manager", glyph: "器", accent: 0xF59E0B, action: Action::OpenUri("devmgmt.msc".into()), extra: "驱动,设备,driver,device,manager" },
        ToolRow { id: "tool:diskmgmt", zh: "磁盘管理", en: "Disk Management", glyph: "盘", accent: 0x0EA5E9, action: Action::OpenUri("diskmgmt.msc".into()), extra: "分区,磁盘,disk,partition,manager" },
        ToolRow { id: "tool:eventvwr", zh: "事件查看器", en: "Event Viewer", glyph: "事", accent: 0x64748B, action: Action::OpenUri("eventvwr.msc".into()), extra: "事件日志,日志,event,viewer,log" },
        ToolRow { id: "tool:cmd", zh: "命令提示符", en: "Command Prompt", glyph: "令", accent: 0x64748B, action: spawn("cmd.exe", &[]), extra: "cmd,命令行,终端,terminal,command,prompt" },
        ToolRow { id: "tool:powershell", zh: "PowerShell", en: "Windows PowerShell", glyph: "P", accent: 0x2563EB, action: spawn("powershell.exe", &[]), extra: "命令行,终端,pwsh,shell,terminal" },
        ToolRow { id: "tool:env", zh: "环境变量", en: "Environment Variables", glyph: "环", accent: 0x22C55E, action: spawn("rundll32.exe", &["sysdm.cpl,EditEnvironmentVariables"]), extra: "path,环境,变量,env,environment" },
        ToolRow { id: "tool:sysprop", zh: "系统属性", en: "System Properties", glyph: "系", accent: 0x8B5CF6, action: Action::OpenUri("sysdm.cpl".into()), extra: "高级系统设置,计算机名,性能,advanced,system,properties" },
        ToolRow { id: "tool:powercfg", zh: "电源选项", en: "Power Options", glyph: "源", accent: 0xF97316, action: Action::OpenUri("powercfg.cpl".into()), extra: "电源计划,power,options,plan" },
        ToolRow { id: "tool:appwiz", zh: "程序和功能", en: "Programs and Features", glyph: "卸", accent: 0x6366F1, action: Action::OpenUri("appwiz.cpl".into()), extra: "卸载软件,卸载程序,uninstall,programs,features" },
        ToolRow { id: "tool:recycle", zh: "回收站", en: "Recycle Bin", glyph: "回", accent: 0x22C55E, action: Action::OpenUri("shell:RecycleBinFolder".into()), extra: "垃圾箱,recycle,bin,trash" },
        ToolRow { id: "tool:snip", zh: "截图工具", en: "Snipping Tool", glyph: "截", accent: 0xEC4899, action: Action::OpenUri("ms-screenclip:".into()), extra: "截屏,屏幕截图,截图,screenshot,snip" },
        ToolRow { id: "tool:notepad", zh: "记事本", en: "Notepad", glyph: "记", accent: 0x38BDF8, action: spawn("notepad.exe", &[]), extra: "文本编辑器,notepad,text" },
        ToolRow { id: "tool:mspaint", zh: "画图", en: "Paint", glyph: "画", accent: 0xF59E0B, action: spawn("mspaint.exe", &[]), extra: "画图板,绘图,mspaint,paint" },
        ToolRow { id: "tool:taskschd", zh: "任务计划程序", en: "Task Scheduler", glyph: "计", accent: 0x8B5CF6, action: Action::OpenUri("taskschd.msc".into()), extra: "计划任务,定时任务,task,scheduler" },
        ToolRow { id: "tool:msconfig", zh: "系统配置", en: "System Configuration", glyph: "配", accent: 0x64748B, action: spawn("msconfig.exe", &[]), extra: "msconfig,启动,引导,引导配置" },
        ToolRow { id: "tool:resmon", zh: "资源监视器", en: "Resource Monitor", glyph: "监", accent: 0xEF4444, action: spawn("resmon.exe", &[]), extra: "性能,资源,resource,monitor" },
        ToolRow { id: "tool:perfmon", zh: "性能监视器", en: "Performance Monitor", glyph: "性", accent: 0x0EA5E9, action: Action::OpenUri("perfmon.msc".into()), extra: "性能,perfmon,performance,monitor" },
        ToolRow { id: "tool:compmgmt", zh: "计算机管理", en: "Computer Management", glyph: "管", accent: 0x64748B, action: Action::OpenUri("compmgmt.msc".into()), extra: "管理,computer,management" },
    ];

    rows.into_iter()
        .map(|row| {
            SearchItem::new(
                row.id,
                row.zh,
                format!("系统工具 · {}", row.en),
                Category::Tool,
                row.glyph,
                row.accent,
                row.action,
                &[row.en],
                &[row.extra],
            )
        })
        .collect()
}

/// Launcher-level commands such as quitting the app.
pub fn builtin_commands() -> Vec<SearchItem> {
    vec![SearchItem::new(
        "cmd:quit",
        "退出 Kite",
        "关闭启动器并释放 Alt + Space 热键",
        Category::Command,
        "退",
        0xEF4444,
        Action::Quit,
        &["Quit Kite", "Exit"],
        &["exit,quit,close,退出,关闭,tuichu,tc"],
    )]
}
