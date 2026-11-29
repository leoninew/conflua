class MemberTerminalUnsupportedError(RuntimeError):
    code = "member_terminal_unsupported"

    def __init__(self) -> None:
        super().__init__("终端仅支持已绑定会话的智能体成员")


class TerminalCapacityExceededError(RuntimeError):
    code = "terminal_limit_reached"

    def __init__(self) -> None:
        super().__init__("终端连接已达上限")


class TerminalUnavailableError(RuntimeError):
    code = "terminal_unavailable"

    def __init__(self) -> None:
        super().__init__("成员终端暂不可用")
