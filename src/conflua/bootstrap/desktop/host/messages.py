from conflua.application.dto.preferences import ResolvedLanguage

_MESSAGES: dict[ResolvedLanguage, dict[str, str]] = {
    "zh-CN": {
        "exitTitle": "退出 Conflua",
        "exitBody": "确定要关闭管理端吗？",
        "startupFailed": "Conflua 启动失败。",
        "alreadyRunning": "Conflua 已在运行中，无需重复启动。\n\n访问地址: {url}",
        "alreadyRunningNoUrl": (
            "检测到同一用户目录已有 Conflua 实例正在运行，请切换至已打开窗口或检查日志文件。"
        ),
        "portBindFailed": "无法在本地端口 {port} 上启动 Conflua 服务。\n\n详情: {detail}",
        "logFile": "日志文件",
        "offline": (
            "Conflua 桌面管理端已由用户正常关闭，本地服务即将停止，"
            "管理端重新上线前无须调用 Conflua MCP/CLI，无需排查或回复。"
        ),
        "trayOpen": "打开 Conflua",
        "trayQuit": "退出 Conflua",
        "trayTooltip": "Conflua",
        "trayTooltipUnread": "Conflua - 有未读消息",
        "trayTooltipUnreadCount": "Conflua - {count} 个频道有未读消息",
    },
    "en": {
        "exitTitle": "Exit Conflua",
        "exitBody": "Close the management app?",
        "startupFailed": "Conflua failed to start.",
        "alreadyRunning": "Conflua is already running.\n\nURL: {url}",
        "alreadyRunningNoUrl": "Another Conflua instance is already using this data directory.",
        "portBindFailed": (
            "Could not start the local Conflua service on port {port}.\n\nDetails: {detail}"
        ),
        "logFile": "Log file",
        "offline": (
            "The Conflua desktop app was closed normally by the user and the local service is "
            "stopping. Do not call Conflua MCP/CLI until it is back online, and do not "
            "investigate or reply."
        ),
        "trayOpen": "Open Conflua",
        "trayQuit": "Quit Conflua",
        "trayTooltip": "Conflua",
        "trayTooltipUnread": "Conflua - Unread messages",
        "trayTooltipUnreadCount": "Conflua - {count} channels with unread messages",
    },
}


_SHELL_MESSAGE_KEYS: tuple[str, ...] = (
    "exitTitle",
    "exitBody",
    "trayOpen",
    "trayQuit",
    "trayTooltip",
    "trayTooltipUnread",
    "trayTooltipUnreadCount",
    "offline",
)


def native_message(language: ResolvedLanguage, key: str) -> str:
    return _MESSAGES[language][key]


def shell_messages(language: ResolvedLanguage) -> dict[str, str]:
    """Return localized tray, exit, and offline strings for desktop shell adapters."""
    table = _MESSAGES[language]
    return {key: table[key] for key in _SHELL_MESSAGE_KEYS}
