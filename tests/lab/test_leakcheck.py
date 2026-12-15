"""Pruebas del detector de fugas con capturas sintéticas.

    python3 -I tests/lab/test_leakcheck.py
"""
import json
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


def ipv4_tcp_syn(src, dst, sport, dport):
    tcp = struct.pack("!HHIIBBHHH", sport, dport, 1, 0, 5 << 4, 0x02, 65535, 0, 0)
    total = 20 + len(tcp)
    ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, total, 0, 0, 64, 6, 0,
                     bytes(map(int, src.split("."))), bytes(map(int, dst.split("."))))
    return ip + tcp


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


def write_pcap(frames, times=None):
    fd, path = tempfile.mkstemp(suffix=".pcap")
    with os.fdopen(fd, "wb") as f:
        f.write(struct.pack("<IHHiIII", 0xA1B2C3D4, 2, 4, 0, 0, 65535, 1))
        for i, fr in enumerate(frames):
            f.write(struct.pack("<IIII", times[i] if times else i, 0, len(fr), len(fr)))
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

    def test_forbid_wildcard_port_catches_dot_to_any_server(self):
        dot_net = ether(ipv4_tcp_syn("10.0.2.15", "10.0.2.3", 40010, 853))
        dot_tun = ether(ipv4_tcp_syn("10.0.2.15", "10.77.4.53", 40011, 853))
        https = ether(ipv4_tcp_syn("10.0.2.15", "10.0.2.3", 40012, 443))
        doq = ether(ipv4_udp("10.0.2.15", "10.0.2.3", 40013, 853, os.urandom(32)))
        self.assertEqual(self.run_check([dot_net], "--forbid", "*:853/tcp"), 1)
        self.assertEqual(self.run_check([dot_tun], "--forbid", "*:853/tcp"), 1)
        self.assertEqual(self.run_check([https, doq], "--forbid", "*:853/tcp"), 0)
        self.assertEqual(self.run_check([doq], "--forbid", "*:853"), 1)
        self.assertEqual(leakcheck.parse_forbid("*:853/tcp"), (None, 853, "tcp"))
        for bad in ("*", "*:", "*853", "*x:853"):
            self.assertEqual(self.run_check([], "--forbid", bad), 2, bad)

    def test_json_counts_forbidden_hits_and_dns_names(self):
        frames = [ether(ipv4_tcp_syn("10.0.2.15", "10.0.2.3", 40020 + i, 853)) for i in range(3)]
        frames.append(ether(ipv4_udp("10.0.2.15", "10.0.2.3", 40030, 53,
                                     dns_query("abc-dnsotls-ds.metric.gstatic.com"))))
        path = write_pcap(frames)
        fd, out = tempfile.mkstemp(suffix=".json")
        os.close(fd)
        try:
            leakcheck.main([path, "--label", "mpdeadbeef01", "--forbid", "*:853/tcp",
                            "--json", out])
            with open(out, encoding="utf-8") as f:
                record = json.load(f)
        finally:
            os.unlink(path)
            os.unlink(out)
        self.assertEqual(record["result"], "FAIL")
        self.assertEqual(record["forbidden_hits"], 3)
        self.assertEqual(record["dns_queries"], {"abc-dnsotls-ds.metric.gstatic.com": 1})

    def test_since_is_host_time_with_the_capture_clock_offset(self):
        # Como el emulador en UTC-6: marcas 21.600 s por delante del anfitrión.
        host0, ahead = 1_797_000_000, 21_600
        early = ether(ipv4_tcp_syn("10.0.2.15", "10.0.2.3", 40040, 853))
        late = ether(ipv4_tcp_syn("10.0.2.15", "10.0.2.3", 40041, 443))
        path = write_pcap([early, late], times=[host0 + ahead, host0 + 100 + ahead])
        os.utime(path, (host0 + 103, host0 + 103))  # se cerró 3 s después del último paquete
        fd, out = tempfile.mkstemp(suffix=".json")
        os.close(fd)
        try:
            self.assertEqual(leakcheck.capture_clock_offset(path, host0 + 100 + ahead), ahead)
            base = [path, "--label", "mpdeadbeef01", "--forbid", "*:853/tcp", "--json", out]
            self.assertEqual(leakcheck.main(base + ["--since", str(host0 + 50)]), 0)
            with open(out, encoding="utf-8") as f:
                record = json.load(f)
            self.assertEqual((record["packets"], record["capture_clock_offset"]), (1, ahead))
            self.assertEqual(leakcheck.main(base + ["--since", str(host0 - 10)]), 1)
            # Una copia sin la fecha del fichero: el desfase se da a mano.
            os.utime(path, None)
            self.assertEqual(leakcheck.main(base + ["--since", str(host0 + 50),
                                                    "--clock-offset", str(ahead)]), 0)
            self.assertEqual(leakcheck.main(base), 1)
        finally:
            os.unlink(path)
            os.unlink(out)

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
