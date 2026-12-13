// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.testutil;

import com.neomambi.unbound.meshcore.util.Clock;

/** Reloj manual para pruebas deterministas. */
public final class TestClock implements Clock {
    private long now;

    public TestClock(long start) {
        this.now = start;
    }

    @Override
    public synchronized long nowMillis() {
        return now;
    }

    public synchronized void set(long t) {
        now = t;
    }

    public synchronized void advance(long ms) {
        now += ms;
    }
}
