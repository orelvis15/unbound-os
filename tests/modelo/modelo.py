import unittest

def route(mode, active, verified, proto):
    if not verified or mode != active:
        return "BLOCK"
    if mode == "TOR" and proto in ("TCP", "DNS"):
        return "TOR"
    if mode == "VPN" and proto in ("TCP", "DNS", "UDP"):
        return "VPN"
    return "BLOCK"

class Peer:
    def __init__(self, name, relay=False):
        self.name, self.relay = name, relay
        self.seen, self.queue, self.inbox = set(), [], []

    def receive(self, packet, now):
        mid, dst, exp, hops, body = packet
        if mid in self.seen or now >= exp or not 1 <= hops <= 4:
            return False
        if dst == self.name:
            self.inbox.append(body)
        elif self.relay and hops > 1:
            self.queue.append((mid, dst, exp, hops-1, body))
        else:
            return False
        self.seen.add(mid)
        return True

class Spec(unittest.TestCase):
    packet = ("m1", "C", 100, 2, b"fixture")

    def test_down(self):
        for m in ("TOR", "VPN"):
            for p in ("TCP", "UDP", "DNS"):
                self.assertEqual(route(m,m,False,p), "BLOCK")

    def test_downgrade(self):
        self.assertEqual(route("TOR","VPN",True,"TCP"), "BLOCK")

    def test_protocols(self):
        for p in ("TCP", "DNS", "UDP"):
            self.assertEqual(route("VPN","VPN",True,p), "VPN")
            self.assertEqual(route("TOR","TOR",True,p),
                             "BLOCK" if p == "UDP" else "TOR")

    def test_offline_relay(self):
        b, c = Peer("B",True), Peer("C")
        self.assertTrue(b.receive(self.packet,1))
        self.assertFalse(b.inbox)
        self.assertTrue(c.receive(b.queue[0],90))
        self.assertFalse(c.receive(b.queue[0],91))
        self.assertEqual(c.inbox,[b"fixture"])

    def test_consent(self):
        self.assertFalse(Peer("B").receive(self.packet,1))

    def test_expiry(self):
        self.assertFalse(Peer("C").receive(self.packet,100))

    def test_hops(self):
        self.assertFalse(Peer("B",True).receive(("x","C",100,1,b"x"),1))

if __name__ == "__main__":
    unittest.main(verbosity=2)
