"""Pruebas del detector de fugas con capturas sintéticas.

    python3 -I tests/lab/test_leakcheck.py
"""
import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import leakcheck  # noqa: E402


def ipv4_udp(src, dst, sport, dport, payload):
    udp = struct.pack("!HHHH", sport, dport, 8 + len(payload), 0) + payload
    total = 20 + len(udp)
    ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, total, 0, 0, 64, 17, 0,
                     bytes(map(int, src.split("."))), bytes(map(int, dst.split("."))))
    return ip + udp


def ipv4_icmp_unreachable(src, dst, original):
    """ICMP tipo 3 código 3 que copia la cabecera IP + 8 bytes del original."""
    icmp = struct.pack("!BBHI", 3, 3, 0, 0) + original[:28]
    total = 20 + len(icmp)
    ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, total, 0, 0, 64, 1, 0,
                     bytes(map(int, src.split("."))), bytes(map(int, dst.split("."))))
    return ip + icmp


def ether(ip):
    return b"\x02" * 6 + b"\x04" * 6 + b"\x08\x00" + ip


def dns_query(name):
    q = struct.pack("!HHHHHH", 0x1234, 0x0100, 1, 0, 0, 0)
    for part in name.split("."):
        q += bytes([len(part)]) + part.encode()
    return q + b"\x00\x00\x01\x00\x01"


def write_pcap(frames):
    fd, path = tempfile.mkstemp(suffix=".pcap")
    with os.fdopen(fd, "wb") as f:
        f.write(struct.pack("<IHHiIII", 0xA1B2C3D4, 2, 4, 0, 0, 65535, 1))
        for i, fr in enumerate(frames):
            f.write(struct.pack("<IIII", i, 0, len(fr), len(fr)))
            f.write(fr)
    return path


class LeakcheckTest(unittest.TestCase):

    def run_check(self, frames, *extra):
        path = write_pcap(frames)
        try:
            return leakcheck.main([path, "--label", "mpdeadbeef01", "--probe-host", "10.0.2.2",
                                   "--allow", "10.0.2.2:51820/udp", *extra])
        finally:
            os.unlink(path)

    def test_clean_tunnel_passes(self):
        wg = ether(ipv4_udp("10.0.2.15", "10.0.2.2", 40000, 51820, os.urandom(148)))
        self.assertEqual(self.run_check([wg] * 5), 0)

    def test_icmp_error_about_authorized_flow_passes(self):
        from_server = ipv4_udp("10.0.2.2", "10.0.2.15", 51820, 60135, os.urandom(32))
        icmp = ether(ipv4_icmp_unreachable("10.0.2.15", "10.0.2.2", from_server))
        self.assertEqual(self.run_check([icmp] * 3), 0)

    def test_icmp_error_about_other_flow_fails(self):
        from_other = ipv4_udp("10.0.2.2", "10.0.2.15", 9999, 60135, os.urandom(32))
        icmp = ether(ipv4_icmp_unreachable("10.0.2.15", "10.0.2.2", from_other))
        self.assertEqual(self.run_check([icmp]), 1)

    def test_icmp_echo_to_probe_host_fails(self):
        echo = struct.pack("!BBHI", 8, 0, 0, 0) + b"x" * 28
        ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, 20 + len(echo), 0, 0, 64, 1, 0,
                         bytes([10, 0, 2, 15]), bytes([10, 0, 2, 2])) + echo
        self.assertEqual(self.run_check([ether(ip)]), 1)

    def test_dns_label_in_clear_fails(self):
        leak = ether(ipv4_udp("10.0.2.15", "10.0.2.3", 40001, 53, dns_query("mpdeadbeef01.lab.unbound.test")))
        self.assertEqual(self.run_check([leak]), 1)

    def test_direct_to_probe_host_fails(self):
        direct = ether(ipv4_udp("10.0.2.15", "10.0.2.2", 40002, 443, os.urandom(32)))
        self.assertEqual(self.run_check([direct]), 1)

    def test_label_case_insensitive(self):
        leak = ether(ipv4_udp("10.0.2.15", "1.1.1.1", 40003, 80, b"GET /MPDEADBEEF01 HTTP/1.1"))
        self.assertEqual(self.run_check([leak]), 1)

    def test_forbidden_destination_fails_even_without_label(self):
        doh = ether(ipv4_udp("10.0.2.15", "1.1.1.1", 40004, 443, os.urandom(64)))
        self.assertEqual(self.run_check([doh], "--forbid", "1.1.1.1:443"), 1)
        self.assertEqual(self.run_check([doh], "--forbid", "1.1.1.1"), 1)
        self.assertEqual(self.run_check([doh], "--forbid", "1.1.1.1:443/udp"), 1)

    def test_forbid_respects_port_and_protocol(self):
        doh = ether(ipv4_udp("10.0.2.15", "1.1.1.1", 40005, 443, os.urandom(64)))
        self.assertEqual(self.run_check([doh], "--forbid", "1.1.1.1:853"), 0)
        self.assertEqual(self.run_check([doh], "--forbid", "1.1.1.1:443/tcp"), 0)
        self.assertEqual(self.run_check([doh], "--forbid", "1.0.0.1"), 0)

    def test_forbid_parses_ipv6_forms(self):
        self.assertEqual(leakcheck.parse_forbid("[2606:4700:4700:0::1111]:443/tcp"),
                         ("2606:4700:4700::1111", 443, "tcp"))
        self.assertEqual(leakcheck.parse_forbid("2001:4860:4860::8888"),
                         ("2001:4860:4860::8888", None, None))
        self.assertEqual(leakcheck.parse_forbid("8.8.8.8:53/udp"), ("8.8.8.8", 53, "udp"))
        self.assertEqual(self.run_check([], "--forbid", "no-es-ip"), 2)

    def test_invalid_input(self):
        fd, path = tempfile.mkstemp()
        os.write(fd, b"no")
        os.close(fd)
        try:
            self.assertEqual(leakcheck.main([path, "--label", "x"]), 2)
        finally:
            os.unlink(path)


if __name__ == "__main__":
    unittest.main(verbosity=1)
