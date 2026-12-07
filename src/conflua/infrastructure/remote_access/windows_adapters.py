import ctypes
import socket
import sys
from dataclasses import dataclass


@dataclass(frozen=True)
class AdapterInfo:
    if_type: int
    description: str
    has_gateway: bool


class _AdapterAddresses(ctypes.Structure):
    _fields_ = [
        ("length", ctypes.c_uint32),
        ("if_index", ctypes.c_uint32),
        ("next", ctypes.c_void_p),
        ("adapter_name", ctypes.c_void_p),
        ("unicast", ctypes.c_void_p),
        ("anycast", ctypes.c_void_p),
        ("multicast", ctypes.c_void_p),
        ("dns_servers", ctypes.c_void_p),
        ("dns_suffix", ctypes.c_void_p),
        ("description", ctypes.c_wchar_p),
        ("friendly_name", ctypes.c_wchar_p),
        ("physical_address", ctypes.c_ubyte * 8),
        ("physical_address_length", ctypes.c_uint32),
        ("flags", ctypes.c_uint32),
        ("mtu", ctypes.c_uint32),
        ("if_type", ctypes.c_uint32),
        ("oper_status", ctypes.c_uint32),
        ("ipv6_if_index", ctypes.c_uint32),
        ("zone_indices", ctypes.c_uint32 * 16),
        ("first_prefix", ctypes.c_void_p),
        ("transmit_link_speed", ctypes.c_uint64),
        ("receive_link_speed", ctypes.c_uint64),
        ("first_wins_server", ctypes.c_void_p),
        ("first_gateway", ctypes.c_void_p),
    ]


def windows_adapter_info() -> dict[str, AdapterInfo]:
    if sys.platform != "win32":
        return {}
    get_addresses = ctypes.WinDLL("iphlpapi.dll", winmode=0x800).GetAdaptersAddresses
    get_addresses.argtypes = [
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_uint32),
    ]
    get_addresses.restype = ctypes.c_uint32
    size = ctypes.c_uint32(15 * 1024)
    include_gateways = 0x80
    error_buffer_overflow = 111
    for _ in range(3):
        buffer = ctypes.create_string_buffer(size.value)
        result = get_addresses(socket.AF_INET, include_gateways, None, buffer, ctypes.byref(size))
        if result != error_buffer_overflow:
            break
    if result != 0:
        raise OSError(result, "GetAdaptersAddresses failed")
    info = {}
    address = ctypes.addressof(buffer)
    while address:
        adapter = _AdapterAddresses.from_address(address)
        if adapter.friendly_name:
            info[adapter.friendly_name] = AdapterInfo(
                adapter.if_type,
                adapter.description or "",
                adapter.length >= ctypes.sizeof(_AdapterAddresses) and bool(adapter.first_gateway),
            )
        address = adapter.next
    return info
