import type { LanguagePreference, LocaleCode, ThemePreference } from "./types.ts";

export const TEXT = {
  "zh-CN": {
    titleConnections: "连接管理",
    titleSettings: "设置",
    titleAdd: "添加设备",
    back: "返回",
    closeLabel: "关闭",
    settingsLabel: "设置",
    addDevice: "添加设备",
    scanQr: "扫一扫",
    scanQrAriaLabel: "扫描桌面端二维码添加设备",
    qrScanErrorGeneric: "无法完成扫码，请手动输入设备地址。",
    qrScanPermissionDenied: "未授予相机权限，您仍可手动输入设备地址连接。",
    qrScanCameraUnavailable: "相机当前不可用，请手动输入设备地址。",
    searchDevices: "搜索设备",
    searchDevicesPlaceholder: "搜索设备名或地址…",
    clearDeviceSearch: "清空设备搜索",
    emptyDevices: "暂无设备。",
    noMatchingDevices: "没有匹配的设备",
    statusOffline: "离线",
    statusChecking: "检测中…",
    offlineRetry: "重新连接",
    offlineRetryPerm: "授予权限并重试",
    unreachableNotice: "目标设备 {name} 不可达，请检查网络或地址，",
    unreachableNoticeGeneric: "目标设备不可达，请检查网络或地址，",
    unreachableNoticeNoRetry: "目标设备 {name} 不可达，请检查网络或地址。",
    unreachableNoticeGenericNoRetry: "目标设备不可达，请检查网络或地址。",
    publicTag: "网关",
    lanTag: "局域网",
    connecting: "连接中…",
    moreActions: "管理设备：",
    copyAddress: "复制地址",
    copied: "已复制",
    copyFailed: "复制失败，请手动复制地址。",
    refresh: "刷新",
    refreshing: "正在刷新…",
    rename: "重命名",
    delete: "移除设备",
    activeCannotDelete: "当前正在连接的设备不能移除，请先切换到其他设备。",
    labelOrigin: "设备地址",
    originPlaceholder: "http://192.168.1.10:9082 或 https://…?device=…",
    originHint: "粘贴目标设备「设置 → 连接」中的完整地址，验证连通并完成配对后保存。",
    labelName: "设备名称（选填）",
    namePlaceholder: "留空默认使用域名或地址",
    cancel: "取消",
    save: "保存",
    renameTitle: "重命名设备",
    renameField: "设备名称",
    deleteTitle: "移除设备",
    deleteBody: "确定要移除「{name}」（{origin}）吗？仅移除本机保存的连接，不影响远端服务。",
    deleteBodyNoOrigin: "确定要移除「{name}」吗？仅移除本机保存的连接，不影响远端服务。",
    deleteEndpointTitle: "移除通道",
    deleteEndpointBody: "要移除「{name}」的{channel}通道（{origin}）吗？其余通道仍会保留。",
    confirmDelete: "确认移除",
    previewPublic: "识别为网关设备通道",
    previewLan: "识别为局域网设备通道",
    errInvalid: "请输入有效的设备完整地址。",
    errPairingLink: "请粘贴目标设备「设置 → 连接」复制的完整访问地址（需包含 ?device=…）。",
    errRequiredName: "请输入设备名称。",
    errOffline: "目标设备当前离线，请确认设备在线后重试。",
    errPermissionDenied: "缺少局域网访问权限，请在系统设置中允许访问本地网络后重试。",
    errTimeout: "连接超时，请检查网络或地址后重试。",
    errSsl: "HTTPS 证书校验失败，请检查目标证书配置。",
    errNotFound: "未找到目标实例，请核对设备地址。",
    errUnreachable: "暂时无法连接目标设备，请检查网络后重试。",
    appearanceTitle: "外观",
    themeSystem: "跟随系统",
    themeLight: "明亮",
    themeDark: "暗色",
    languageTitle: "语言",
    languageSystem: "跟随系统",
    autoReadTitle: "自动朗读",
    autoReadEnable: "启用自动朗读",
    autoReadHint: "在当前聊天室收到智能体新消息时自动朗读内容，并在消息气泡右上角显示朗读按钮。",
    keepAliveTitle: "后台保持连接",
    keepAliveEnable: "启用后台保持连接",
    keepAliveHint: "默认关闭。开启后将显示常驻通知以尽量保持后台消息接收，会增加耗电；可随时在此或通知栏点击「停止」关闭。",
    deviceLabelTitle: "设备名称",
    clearDeviceLabel: "清空设备名称",
    deviceLabelHint: "用于发起配对时的默认设备名称，留空使用系统默认名称。",
    deviceLabelSaved: "设备名称已保存",
    deviceLabelReset: "已恢复默认设备名称",
    deviceLabelControlChars: "设备名称不能包含控制字符或换行符。",
    aboutTitle: "关于",
    versionLabel: "版本",
    versionUnavailable: "版本不可用",
    githubRepoLabel: "Conflua 的 GitHub 仓库",
    updateBadgeHint: "发现新版本",
    updateIdle: "可从 GitHub Releases 检查更新",
    updateChecking: "正在检查更新…",
    updateUpToDate: "当前已是最新版本",
    updateAvailable: "发现新版本 {version}",
    updateDownloading: "正在下载更新…",
    updateDownloadingVersion: "正在下载 {version}…",
    updateDownloadingPercent: "下载中 {percent}%",
    updateVerifying: "正在校验安装包…",
    updatePermissionRequired: "{version} 已下载，需要授予安装权限",
    updateReadyToInstall: "{version} 已下载并校验完成",
    updateInstalling: "正在拉起系统安装…",
    updateCheckBtn: "检查更新",
    updateDownloadBtn: "下载更新",
    updateViewChangelogBtn: "查看变更",
    updateChangelogTitle: "变更说明",
    updateChangelogTitleVersion: "{version} 变更说明",
    updateInstallBtn: "立即安装",
    updateAuthorizeInstallBtn: "授权并安装",
    updateRetryBtn: "重试",
    updatePermissionHint: "请先在系统设置中允许 Conflua 安装应用，返回后将继续安装。",
    updateErrRateLimited: "GitHub API 访问受限，请稍后重试或前往 GitHub Releases 手动下载。",
    updateErrTimeout: "连接 GitHub 超时，请检查网络或代理后重试。",
    updateErrNetwork: "无法连接 GitHub，请检查网络或代理后重试。",
    updateErrInterrupted: "下载中断，安装包未下载完整，请检查网络或代理后重试。",
    updateErrVerification: "安装包完整性校验失败，请重试或前往 GitHub Releases 下载。",
    updateErrUnsupported: "当前平台暂不支持应用内更新。",
    updateErrGeneric: "更新检查或下载失败，请稍后重试。",
  },
  en: {
    titleConnections: "Connections",
    titleSettings: "Settings",
    titleAdd: "Add device",
    back: "Back",
    closeLabel: "Close",
    settingsLabel: "Settings",
    addDevice: "Add device",
    scanQr: "Scan QR",
    scanQrAriaLabel: "Scan desktop QR code to add device",
    qrScanErrorGeneric: "Unable to scan QR code. Please enter the device address manually.",
    qrScanPermissionDenied:
      "Camera permission was denied. You can still enter the device address manually.",
    qrScanCameraUnavailable:
      "Camera is unavailable. Please enter the device address manually.",
    searchDevices: "Search devices",
    searchDevicesPlaceholder: "Search device name or address...",
    clearDeviceSearch: "Clear device search",
    emptyDevices: "No devices yet.",
    noMatchingDevices: "No matching devices",
    statusOffline: "Offline",
    statusChecking: "Checking…",
    offlineRetry: "Reconnect",
    offlineRetryPerm: "Grant Permission & Retry",
    unreachableNotice: "Target device {name} is unreachable. Check your network or address, ",
    unreachableNoticeGeneric: "Target device is unreachable. Check your network or address, ",
    unreachableNoticeNoRetry: "Target device {name} is unreachable. Check your network or address.",
    unreachableNoticeGenericNoRetry: "Target device is unreachable. Check your network or address.",
    publicTag: "GATE",
    lanTag: "LAN",
    connecting: "Connecting…",
    moreActions: "Manage device: ",
    copyAddress: "Copy address",
    copied: "Copied",
    copyFailed: "Could not copy address.",
    refresh: "Refresh",
    refreshing: "Refreshing…",
    rename: "Rename",
    delete: "Remove device",
    activeCannotDelete: "The active device cannot be removed. Switch to another device first.",
    labelOrigin: "Device address",
    originPlaceholder: "http://192.168.1.10:9082 or https://…?device=…",
    originHint:
      "Paste the complete address from the target device's Settings → Connection. Saved after reachability check and pairing.",
    labelName: "Device name (optional)",
    namePlaceholder: "Defaults to hostname or address",
    cancel: "Cancel",
    save: "Save",
    renameTitle: "Rename device",
    renameField: "Device name",
    deleteTitle: "Remove device",
    deleteBody: 'Remove "{name}" ({origin})? This only removes saved connections on this device.',
    deleteBodyNoOrigin: 'Remove "{name}"? This only removes saved connections on this device.',
    deleteEndpointTitle: "Remove channel",
    deleteEndpointBody:
      'Remove the {channel} channel ({origin}) from "{name}"? Other channels will be kept.',
    confirmDelete: "Remove",
    previewPublic: "GATE device channel",
    previewLan: "LAN device channel",
    errInvalid: "Enter a valid complete device address.",
    errPairingLink:
      "Paste the full access URL copied from Settings → Connection on the target device (including ?device=…).",
    errRequiredName: "Enter a device name.",
    errOffline: "The target device is currently offline. Check that it is online and try again.",
    errPermissionDenied:
      "Local network permission was denied. Allow local network access in system settings and try again.",
    errTimeout: "Connection timed out. Check your network and try again.",
    errSsl: "HTTPS certificate verification failed. Check the target TLS configuration.",
    errNotFound: "Target device was not found. Check the saved device address.",
    errUnreachable: "Unable to reach the target device. Check your network and try again.",
    appearanceTitle: "Appearance",
    themeSystem: "System",
    themeLight: "Light",
    themeDark: "Dark",
    languageTitle: "Language",
    languageSystem: "System",
    autoReadTitle: "Auto read aloud",
    autoReadEnable: "Enable auto read aloud",
    autoReadHint:
      "Automatically read new agent messages aloud in the active chat room and show a speaker action on message bubbles.",
    keepAliveTitle: "Background connection",
    keepAliveEnable: "Keep connection in background",
    keepAliveHint:
      "Off by default. Shows a persistent notification to help keep messages arriving in the background, which uses more battery. You can stop it anytime here or from the notification.",
    deviceLabelTitle: "Device label",
    clearDeviceLabel: "Clear device label",
    deviceLabelHint:
      "Default device name used when requesting pairing. Leave blank to use the system default.",
    deviceLabelSaved: "Device name saved",
    deviceLabelReset: "Restored default device name",
    deviceLabelControlChars: "Device name cannot contain control characters or line breaks.",
    aboutTitle: "About",
    versionLabel: "Version",
    versionUnavailable: "Version unavailable",
    githubRepoLabel: "Conflua on GitHub",
    updateBadgeHint: "Update available",
    updateIdle: "Check GitHub Releases for updates",
    updateChecking: "Checking for updates…",
    updateUpToDate: "You are up to date",
    updateAvailable: "New version {version} available",
    updateDownloading: "Downloading update…",
    updateDownloadingVersion: "Downloading {version}…",
    updateDownloadingPercent: "Downloading {percent}%",
    updateVerifying: "Verifying package…",
    updatePermissionRequired: "{version} downloaded; install permission required",
    updateReadyToInstall: "{version} downloaded and verified",
    updateInstalling: "Opening system installer…",
    updateCheckBtn: "Check for updates",
    updateDownloadBtn: "Download update",
    updateViewChangelogBtn: "View changelog",
    updateChangelogTitle: "Changelog",
    updateChangelogTitleVersion: "{version} Changelog",
    updateInstallBtn: "Install now",
    updateAuthorizeInstallBtn: "Allow and install",
    updateRetryBtn: "Retry",
    updatePermissionHint:
      "Allow Conflua to install apps in system settings, then return to continue installation.",
    updateErrRateLimited:
      "GitHub API rate limit reached. Try again later or download directly from GitHub Releases.",
    updateErrTimeout:
      "Timed out connecting to GitHub. Check your network or proxy and try again.",
    updateErrNetwork: "Unable to reach GitHub. Check your network or proxy and try again.",
    updateErrInterrupted:
      "Download interrupted before completion. Check your network or proxy and try again.",
    updateErrVerification:
      "Package integrity verification failed. Retry or download from GitHub Releases.",
    updateErrUnsupported: "In-app updates are not supported on this platform.",
    updateErrGeneric: "Failed to check or download the update. Please try again later.",
  },
} as const;

export type TextKey = keyof (typeof TEXT)["zh-CN"];

export function detectSystemLocale(): LocaleCode {
  const lang = (navigator.language || "").toLowerCase();
  return lang.startsWith("en") ? "en" : "zh-CN";
}

export function normalizeTheme(raw: unknown): ThemePreference {
  return raw === "light" || raw === "dark" ? raw : "system";
}

export function normalizeLanguage(raw: unknown): LanguagePreference {
  if (raw === "zh-CN" || raw === "en") return raw;
  if (typeof raw === "string") {
    const lower = raw.trim().toLowerCase();
    if (lower.startsWith("en")) return "en";
    if (lower.startsWith("zh")) return "zh-CN";
  }
  return "system";
}

export function normalizeLocale(raw: unknown, fallbackSystemLocale?: LocaleCode): LocaleCode {
  if (raw === "en") return "en";
  if (raw === "zh-CN") return "zh-CN";
  if (typeof raw === "string") {
    const lower = raw.trim().toLowerCase();
    if (lower.startsWith("en")) return "en";
    if (lower.startsWith("zh")) return "zh-CN";
  }
  return fallbackSystemLocale || detectSystemLocale();
}

export function translate(locale: LocaleCode, key: TextKey): string {
  const dict = TEXT[locale] || TEXT["zh-CN"];
  return dict[key] || TEXT["zh-CN"][key] || key;
}
