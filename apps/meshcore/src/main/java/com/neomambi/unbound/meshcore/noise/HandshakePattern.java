// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.noise;

import java.util.List;

/**
 * Patrones de Noise usados por Unbound (sin diseñar patrones propios):
 * <ul>
 *   <li>XX: el de Neo Mambí, interactivo y mutuamente autenticado.</li>
 *   <li>X: patrón unidireccional estándar (§7.4) para sobres diferidos: el
 *       remitente conoce la clave estática del destinatario y envía la suya cifrada.</li>
 * </ul>
 */
public enum HandshakePattern {
    XX("XX", false, false,
            List.of(List.of(Token.E), List.of(Token.E, Token.EE, Token.S, Token.ES), List.of(Token.S, Token.SE))),
    X("X", true, true, List.of(List.of(Token.E, Token.ES, Token.S, Token.SS)));

    enum Token { E, S, EE, ES, SE, SS }

    final String name;
    /** Pre-mensaje "<- s": el iniciador conoce de antemano la estática del respondedor. */
    final boolean responderStaticPremessage;
    final boolean oneWay;
    final List<List<Token>> messages;

    HandshakePattern(String name, boolean responderStaticPremessage, boolean oneWay, List<List<Token>> messages) {
        this.name = name;
        this.responderStaticPremessage = responderStaticPremessage;
        this.oneWay = oneWay;
        this.messages = messages;
    }

    public String protocolName() {
        return "Noise_" + name + "_25519_ChaChaPoly_SHA256";
    }

    public boolean isOneWay() {
        return oneWay;
    }

    public int messageCount() {
        return messages.size();
    }
}
