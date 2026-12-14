// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.envelope.DestinationTokens;
import com.neomambi.unbound.meshcore.envelope.Envelope;
import com.neomambi.unbound.meshcore.envelope.EnvelopeCrypto;
import com.neomambi.unbound.meshcore.envelope.LinkFrame;
import com.neomambi.unbound.meshcore.neomambi.Announcement;
import com.neomambi.unbound.meshcore.neomambi.ContactUrl;
import com.neomambi.unbound.meshcore.neomambi.FragmentPayload;
import com.neomambi.unbound.meshcore.neomambi.FragmentReassembler;
import com.neomambi.unbound.meshcore.neomambi.Fragmenter;
import com.neomambi.unbound.meshcore.neomambi.MessageType;
import com.neomambi.unbound.meshcore.neomambi.NoisePayload;
import com.neomambi.unbound.meshcore.neomambi.NoiseSession;
import com.neomambi.unbound.meshcore.neomambi.NoiseSessionManager;
import com.neomambi.unbound.meshcore.neomambi.Packet;
import com.neomambi.unbound.meshcore.neomambi.PacketCodec;
import com.neomambi.unbound.meshcore.neomambi.PacketDeduplicator;
import com.neomambi.unbound.meshcore.neomambi.PacketSigning;
import com.neomambi.unbound.meshcore.neomambi.PeerId;
import com.neomambi.unbound.meshcore.neomambi.PrivateMessage;
import com.neomambi.unbound.meshcore.neomambi.ProtocolConstants;
import com.neomambi.unbound.meshcore.neomambi.RelayRule;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.Clock;
import com.neomambi.unbound.meshcore.util.Hex;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Nodo de UnboundMesh: une la capa de compatibilidad Neo Mambí (ANNOUNCE, relé por
 * inundación, Noise XX en vivo) con la extensión de entrega diferida (sobres 0x30,
 * cola persistente y recibos autenticados). Es la clase que usa el servicio Android.
 *
 * <p>Hilos: todos los métodos públicos son seguros entre hilos. Las tramas salientes y
 * los avisos al {@link MeshListener} se emiten después de soltar el bloqueo interno, así
 * un transporte síncrono no puede reentrar en mitad de una operación.
 */
public final class MeshNode implements MeshNodeApi {
    public static final int ADD_OK = 0;
    public static final int ADD_ALREADY_KNOWN = 1;
    public static final int ADD_INVALID = 2;
    /** La tarjeta corresponde a un contacto existente con otras claves: aviso y nueva verificación. */
    public static final int ADD_KEY_CHANGED = 3;
    public static final int ADD_SELF = 4;

    private static final int NOISE_MSG2_MIN_SIZE = 80;
    private static final int MAX_BUFFERED_ENCRYPTED = 16;
    private static final int MAX_PENDING_PEERS = 64;
    private static final long BUFFERED_TTL_MS = 30_000L;
    private static final int TOKEN_PAST_HOURS = 25;
    private static final int TOKEN_FUTURE_HOURS = 1;

    private final Object lock = new Object();
    private final MeshConfig cfg;
    private final PersistentStore store;
    private final Clock clock;
    private final RandomSource random;
    private final Identity me;

    private final Map<String, Contact> contacts = new LinkedHashMap<>();
    private final Map<PeerId, String> contactByPeer = new HashMap<>();
    private final Map<String, byte[]> pairKeys = new HashMap<>();
    private final Map<String, String> tokenIndex = new HashMap<>();
    private long tokenIndexHour = Long.MIN_VALUE;

    private final RelayPolicy policy;
    private final StoreForwardQueue queue = new StoreForwardQueue();
    private final Map<String, OutboundRecord> outbound = new HashMap<>();
    private final SeenSet seen;
    private final LinkedHashSet<String> liveSeen = new LinkedHashSet<>();

    private final Map<String, LinkState> links = new LinkedHashMap<>();
    private final PacketDeduplicator dedup = new PacketDeduplicator();
    private final FragmentReassembler reassembler = new FragmentReassembler();
    private final NoiseSessionManager sessions;
    private final Map<PeerId, PeerEntry> peers = new LinkedHashMap<>();
    private final Map<PeerId, List<Buffered>> pendingEncrypted = new LinkedHashMap<>();

    private final List<MeshListener> listeners = new CopyOnWriteArrayList<>();
    private final List<Outgoing> outbox = new ArrayList<>();
    private final List<Runnable> events = new ArrayList<>();

    private boolean discoveryEnabled;
    private long discoveryUntil;
    private long lastAnnounce = Long.MIN_VALUE / 2;
    private long storageErrors;
    private long frameErrors;

    private static final class LinkState {
        final Link link;
        final PeerId hopId;
        final Map<String, Long> offeredAt = new HashMap<>();

        LinkState(Link link, PeerId hopId) {
            this.link = link;
            this.hopId = hopId;
        }

        int threshold(MeshConfig cfg) {
            return Math.min(cfg.fragmentThreshold, link.maxFrameSize());
        }
    }

    private static final class PeerEntry {
        String nickname;
        byte[] noiseKey;
        byte[] signingKey;
        int capabilities;
        long lastSeen;
    }

    private static final class Buffered {
        final Packet packet;
        final long at;

        Buffered(Packet packet, long at) {
            this.packet = packet;
            this.at = at;
        }
    }

    private static final class Outgoing {
        final Link link;
        final byte[] frame;

        Outgoing(Link link, byte[] frame) {
            this.link = link;
            this.frame = frame;
        }
    }

    @FunctionalInterface
    private interface Body<T> {
        T run() throws Exception;
    }

    /**
     * Abre el nodo sobre un almacén persistente: carga (o crea) identidad, contactos,
     * política, cola, estados y IDs vistos. Un reinicio con el mismo almacén continúa
     * donde se quedó.
     */
    public MeshNode(MeshConfig config, PersistentStore store, Clock clock, RandomSource random) throws IOException {
        this.cfg = config;
        this.store = store;
        this.clock = clock;
        this.random = random;
        byte[] id = store.read("identity");
        if (id == null) {
            Identity generated = Identity.generate(random);
            store.write("identity", generated.encode());
            this.me = generated;
        } else {
            this.me = Identity.decode(id);
        }
        this.sessions = new NoiseSessionManager(me.noiseKeyPair(), random);
        this.policy = RelayPolicy.decode(store.read("policy"));
        this.seen = new SeenSet(store, config.maxSeenIds);
        seen.load();
        for (String key : store.list("c.")) {
            byte[] b = store.read(key);
            if (b == null) continue;
            try {
                indexContact(Contact.decode(b));
            } catch (WireFormatException | CryptoException e) {
                storageErrors++;
            }
        }
        for (String key : store.list("q.")) {
            byte[] b = store.read(key);
            if (b == null) continue;
            try {
                queue.put(QueueItem.decode(b));
            } catch (WireFormatException e) {
                store.delete(key);
                storageErrors++;
            }
        }
        for (String key : store.list("o.")) {
            byte[] b = store.read(key);
            if (b == null) continue;
            try {
                OutboundRecord r = OutboundRecord.decode(key.substring(2), b);
                outbound.put(r.id, r);
            } catch (WireFormatException e) {
                storageErrors++;
            }
        }
    }

    // ------------------------------------------------------------------ API pública

    @Override
    public void addListener(MeshListener l) {
        listeners.add(l);
    }

    @Override
    public void removeListener(MeshListener l) {
        listeners.remove(l);
    }

    @Override
    public String peerIdHex() {
        return me.peerId.hex();
    }

    /** URL {@code neomambi://contact} propia para mostrar como QR. */
    @Override
    public String getIdentityUrl() {
        return ContactUrl.of(me.noisePublic(), me.signingPublic(), cfg.nickname).encode();
    }

    /** Huella propia (SHA-256 de la clave Noise) para comparar a mano. */
    @Override
    public String fingerprint() {
        return Hex.encode(PeerId.fingerprint(me.noisePublic()));
    }

    /**
     * Encola un mensaje para un contacto verificado y devuelve su ID aleatorio
     * (32 hex). El mensaje se cifra para el destinatario antes de salir de aquí.
     */
    @Override
    public String sendLocal(String contactId, byte[] body, long ttlMillis) throws MeshException {
        return lockedChecked(() -> doSendLocal(contactId, body, ttlMillis));
    }

    @Override
    public int getMessageState(String messageId) {
        return locked(() -> {
            OutboundRecord r = outbound.get(messageId);
            return r == null ? MessageState.UNKNOWN : r.state;
        });
    }

    /**
     * Consentimiento explícito de relé (revocable): cuota en bytes y vencimiento. Al
     * desactivarlo se borran los sobres ajenos retenidos.
     */
    @Override
    public void allowRelay(boolean enabled, long quotaBytes, long expiresAtMillis) {
        locked(() -> {
            policy.enabled = enabled;
            policy.quotaBytes = Math.max(0, Math.min(quotaBytes, cfg.profileQueueBytes));
            policy.expiresAt = expiresAtMillis;
            store.write("policy", policy.encode());
            if (!policy.consentActive(clock.nowMillis())) {
                purgeRelayItems();
            } else {
                shrinkRelayItems(policy.quotaBytes);
                offerAll();
            }
            return null;
        });
    }

    /** Nivel de batería inyectado por el servicio (−1 = desconocido). */
    @Override
    public void setBatteryLevel(int percent, boolean charging) {
        locked(() -> {
            policy.batteryPercent = percent;
            policy.charging = charging;
            return null;
        });
    }

    /** Revoca un contacto: cancela sesiones y purga sus pendientes. Devuelve false si no existía. */
    @Override
    public boolean revokePeer(String contactId) {
        return locked(() -> {
            Contact c = contacts.get(contactId);
            if (c == null) return false;
            PeerId pid = c.peerId();
            sessions.remove(pid);
            pendingEncrypted.remove(pid);
            purgeOwnItemsFor(contactId);
            contacts.remove(contactId);
            contactByPeer.remove(pid);
            pairKeys.remove(contactId);
            tokenIndexHour = Long.MIN_VALUE;
            store.delete("c." + contactId);
            return true;
        });
    }

    /** Descubrimiento temporal: solo se emiten ANNOUNCE mientras esté activo. */
    @Override
    public void setDiscoveryEnabled(boolean enabled, long untilMillis) {
        locked(() -> {
            discoveryEnabled = enabled;
            discoveryUntil = untilMillis;
            if (discoveryActive(clock.nowMillis())) announce();
            return null;
        });
    }

    @Override
    public boolean isDiscoveryActive() {
        return locked(() -> discoveryActive(clock.nowMillis()));
    }

    /** Añade un contacto verificado por QR. Devuelve ADD_*. */
    @Override
    public int addContact(String contactUrl) {
        return locked(() -> doAddContact(contactUrl, false));
    }

    /**
     * Igual que {@link #addContact} pero sin la heurística de apodo: para dos personas
     * distintas con el mismo nombre. Una clave coincidente sigue contando como cambio.
     */
    @Override
    public int addContactAsNew(String contactUrl) {
        return locked(() -> doAddContact(contactUrl, true));
    }

    /**
     * Acepta las claves nuevas de un contacto tras la verificación del usuario (la
     * tarjeta se escaneó y la huella se comparó). Solo si hay claves pendientes.
     */
    @Override
    public boolean confirmIdentityChange(String contactId) {
        return locked(() -> {
            Contact c = contacts.get(contactId);
            if (c == null || c.status != Contact.IDENTITY_CHANGED || c.pendingNoiseKey() == null) return false;
            sessions.remove(c.peerId());
            contactByPeer.remove(c.peerId());
            Contact updated = c.withConfirmedChange();
            saveContact(updated);
            return true;
        });
    }

    @Override
    public List<Contact> listContacts() {
        return locked(() -> new ArrayList<>(contacts.values()));
    }

    /** Lista de contactos como array JSON (contrato AIDL). */
    @Override
    public String listContactsJson() {
        return locked(() -> {
            StringBuilder sb = new StringBuilder("[");
            long now = clock.nowMillis();
            boolean first = true;
            for (Contact c : contacts.values()) {
                if (!first) sb.append(',');
                first = false;
                PeerEntry pe = peers.get(c.peerId());
                sb.append(c.toJson(pe != null && now - pe.lastSeen <= ProtocolConstants.PEER_TIMEOUT_MS));
            }
            return sb.append(']').toString();
        });
    }

    /** Borra la cola completa (propios y ajenos). Los mensajes propios pasan a REJECTED. */
    @Override
    public void purgeQueue() {
        locked(() -> {
            for (QueueItem q : queue.all()) dropItem(q, MessageState.REJECTED);
            return null;
        });
    }

    /** Mantenimiento periódico (llamar cada 1–5 s): caducidad, anuncios y reofertas. */
    @Override
    public void tick() {
        locked(() -> {
            long now = clock.nowMillis();
            expire(now);
            if (discoveryActive(now) && now - lastAnnounce >= cfg.announceIntervalMs) announce();
            offerAll();
            return null;
        });
    }

    /** Parada ordenada: LEAVE firmado si el descubrimiento estaba activo. */
    @Override
    public void shutdown() {
        locked(() -> {
            if (discoveryActive(clock.nowMillis())) {
                Packet leave = Packet.broadcast(MessageType.LEAVE, me.peerId, new byte[0], ProtocolConstants.DEFAULT_TTL,
                        clock.nowMillis());
                sendOwn(PacketSigning.sign(leave, me.signingSeed()));
            }
            return null;
        });
    }

    /** Estadísticas para la interfaz y las pruebas. */
    @Override
    public QueueStats queueStats() {
        return locked(() -> {
            int own = 0;
            int relay = 0;
            for (QueueItem q : queue.all()) if (q.isOwn()) own++; else relay++;
            return new QueueStats(own, relay, queue.totalBytes(), queue.relayBytes(), seen.size(),
                    policy.relayAllowed(clock.nowMillis(), cfg), storageErrors, frameErrors);
        });
    }

    /** Ocupación de la cola en JSON (contrato AIDL). */
    @Override
    public String queueStatsJson() {
        QueueStats q = queueStats();
        return "{\"ownItems\":" + q.ownItems + ",\"relayItems\":" + q.relayItems + ",\"totalBytes\":" + q.totalBytes
                + ",\"relayBytes\":" + q.relayBytes + ",\"relaying\":" + q.relaying + "}";
    }

    /** Resumen de la cola. */
    public static final class QueueStats {
        public final int ownItems;
        public final int relayItems;
        public final long totalBytes;
        public final long relayBytes;
        public final int seenIds;
        public final boolean relaying;
        public final long storageErrors;
        /** Tramas recibidas que provocaron un error inesperado y se descartaron. */
        public final long frameErrors;

        QueueStats(int ownItems, int relayItems, long totalBytes, long relayBytes, int seenIds, boolean relaying,
                   long storageErrors, long frameErrors) {
            this.ownItems = ownItems;
            this.relayItems = relayItems;
            this.totalBytes = totalBytes;
            this.relayBytes = relayBytes;
            this.seenIds = seenIds;
            this.relaying = relaying;
            this.storageErrors = storageErrors;
            this.frameErrors = frameErrors;
        }
    }

    // ------------------------------------------------------------------ transporte

    @Override
    public void onLinkUp(Link link) {
        locked(() -> {
            links.put(link.id(), new LinkState(link, new PeerId(random.bytes(8))));
            if (discoveryActive(clock.nowMillis())) announce();
            offerAll();
            return null;
        });
    }

    @Override
    public void onLinkDown(String linkId) {
        locked(() -> {
            links.remove(linkId);
            // Regla de freedom-mesh: cualquier enlace caído borra todas las sesiones Noise.
            sessions.clear();
            pendingEncrypted.clear();
            for (QueueItem q : queue.all()) q.answeredBy.remove(linkId);
            return null;
        });
    }

    @Override
    public void onFrame(String linkId, byte[] frame) {
        locked(() -> {
            try {
                handleFrame(linkId, frame);
            } catch (IOException e) {
                storageErrors++;
            } catch (RuntimeException e) {
                // Una trama remota nunca debe tumbar el servicio: se descarta y se cuenta.
                frameErrors++;
            }
            return null;
        });
    }

    // ------------------------------------------------------------------ envío propio

    private String doSendLocal(String contactId, byte[] body, long ttlMillis) throws MeshException, IOException {
        if (body == null || body.length > EnvelopeCrypto.MAX_BODY) {
            throw new MeshException(MeshException.Reason.INVALID_ARGUMENT, "cuerpo vacío o > " + EnvelopeCrypto.MAX_BODY);
        }
        if (ttlMillis <= 0 || ttlMillis > Envelope.MAX_LIFETIME_MS) {
            throw new MeshException(MeshException.Reason.INVALID_ARGUMENT, "caducidad fuera de (0, 24 h]");
        }
        Contact c = contacts.get(contactId);
        if (c == null) throw new MeshException(MeshException.Reason.UNKNOWN_CONTACT, "contacto desconocido");
        if (c.status != Contact.VERIFIED) {
            throw new MeshException(MeshException.Reason.IDENTITY_CHANGED, "la identidad del contacto cambió: verificar");
        }
        long now = clock.nowMillis();
        byte[] id = random.bytes(Envelope.ID_SIZE);
        Envelope env = seal(c, id, now + ttlMillis, EnvelopeCrypto.messagePayload(now, body), now);
        QueueItem item = new QueueItem(QueueItem.OWN_MESSAGE, env, "", contactId, now);
        List<QueueItem> evicted = new ArrayList<>();
        if (queue.admit(item, cfg, Long.MAX_VALUE, evicted) != StoreForwardQueue.Admission.ACCEPTED) {
            throw new MeshException(MeshException.Reason.QUEUE_FULL, "cola llena");
        }
        String idHex = env.idHex();
        try {
            store.write(item.key(), item.encode());
            OutboundRecord rec = new OutboundRecord(idHex, contactId, MessageState.QUEUED, env.expiresAt, now);
            store.write(rec.key(), rec.encode());
            outbound.put(idHex, rec);
            seen.add(idHex, env.expiresAt);
        } catch (IOException e) {
            queue.remove(idHex);
            throw new MeshException(MeshException.Reason.STORAGE, "no se pudo persistir", e);
        }
        for (QueueItem v : evicted) store.delete(v.key());
        events.add(() -> {
            for (MeshListener l : listeners) l.onMessageState(idHex, MessageState.QUEUED);
        });
        offerAll();
        if (cfg.liveNoiseDelivery && Bytes.isValidUtf8(body)) sendLive(c, idHex, Bytes.fromUtf8(body), now);
        return idHex;
    }

    private Envelope seal(Contact c, byte[] id, long expiresAt, byte[] payload, long now) {
        byte[] token = DestinationTokens.token(pairKeys.get(c.id), c.noiseKey(), DestinationTokens.epochHour(now));
        byte[] header = Envelope.header(id, token, expiresAt, cfg.maxHops);
        byte[] ct = EnvelopeCrypto.seal(me.noiseKeyPair(), c.noiseKey(), header, payload, random);
        return new Envelope(id, token, expiresAt, cfg.maxHops, cfg.maxHops, ct);
    }

    private void queueReceipt(Contact c, byte[] refId, long now) throws IOException {
        byte[] id = random.bytes(Envelope.ID_SIZE);
        Envelope env = seal(c, id, now + cfg.receiptLifetimeMs, EnvelopeCrypto.receiptPayload(refId, now), now);
        QueueItem item = new QueueItem(QueueItem.OWN_RECEIPT, env, "", c.id, now);
        List<QueueItem> evicted = new ArrayList<>();
        if (queue.admit(item, cfg, Long.MAX_VALUE, evicted) != StoreForwardQueue.Admission.ACCEPTED) return;
        store.write(item.key(), item.encode());
        seen.add(env.idHex(), env.expiresAt);
        for (QueueItem v : evicted) store.delete(v.key());
    }

    // ------------------------------------------------------------------ contactos

    private int doAddContact(String url, boolean ignoreNickname) throws IOException {
        ContactUrl u = ContactUrl.parseVerified(url);
        if (u == null || u.signingKeyHex == null) return ADD_INVALID;
        byte[] nk = u.noiseKey();
        byte[] sk = u.signingKey();
        if (Arrays.equals(nk, me.noisePublic())) return ADD_SELF;
        String nick = u.nickname.strip();
        for (Contact c : contacts.values()) {
            if (c.status == Contact.IDENTITY_CHANGED && Arrays.equals(c.pendingNoiseKey(), nk)
                    && Arrays.equals(c.pendingSigningKey(), sk)) {
                // Se escaneó en persona la tarjeta con las claves nuevas: es la nueva verificación.
                sessions.remove(c.peerId());
                contactByPeer.remove(c.peerId());
                saveContact(c.withConfirmedChange());
                return ADD_ALREADY_KNOWN;
            }
            boolean sameNoise = Arrays.equals(c.noiseKey(), nk);
            boolean sameSign = Arrays.equals(c.signingKey(), sk);
            boolean sameNick = !ignoreNickname && !nick.isEmpty()
                    && !nick.equals(ProtocolConstants.FALLBACK_NICKNAME) && nick.equals(c.nickname);
            if (sameNoise && sameSign) {
                if (c.status == Contact.IDENTITY_CHANGED) saveContact(c.withReverified());
                return ADD_ALREADY_KNOWN;
            }
            if (sameNoise || sameSign || sameNick) {
                flagIdentityChanged(c, nk, sk);
                return ADD_KEY_CHANGED;
            }
        }
        String id = Hex.encode(random.bytes(16));
        Contact c = new Contact(id, nick.isEmpty() ? ProtocolConstants.FALLBACK_NICKNAME : nick, nk, sk, Contact.VERIFIED,
                null, null, clock.nowMillis());
        try {
            DestinationTokens.pairKey(me.noiseKeyPair().privateKey(), me.noisePublic(), nk);
        } catch (CryptoException e) {
            return ADD_INVALID;
        }
        saveContact(c);
        return ADD_OK;
    }

    private void saveContact(Contact c) throws IOException {
        store.write("c." + c.id, c.encode());
        try {
            indexContact(c);
        } catch (CryptoException e) {
            throw new IOException("clave de contacto inválida", e);
        }
    }

    private void indexContact(Contact c) throws CryptoException {
        contacts.put(c.id, c);
        contactByPeer.put(c.peerId(), c.id);
        pairKeys.put(c.id, DestinationTokens.pairKey(me.noiseKeyPair().privateKey(), me.noisePublic(), c.noiseKey()));
        tokenIndexHour = Long.MIN_VALUE;
    }

    /**
     * MESH-05: otra identidad se presenta como este contacto. Se bloquean los envíos,
     * se cancelan los pendientes cifrados para la clave antigua (no se recifran para la
     * nueva) y se avisa a la interfaz.
     */
    private void flagIdentityChanged(Contact c, byte[] newNoise, byte[] newSigning) throws IOException {
        Contact flagged = c.withIdentityChange(newNoise, newSigning);
        store.write("c." + c.id, flagged.encode());
        contacts.put(c.id, flagged);
        sessions.remove(c.peerId());
        pendingEncrypted.remove(c.peerId());
        purgeOwnItemsFor(c.id);
        tokenIndexHour = Long.MIN_VALUE;
        String id = c.id;
        events.add(() -> {
            for (MeshListener l : listeners) l.onIdentityChanged(id);
        });
    }

    private Contact contactFor(PeerId p) {
        String id = contactByPeer.get(p);
        return id == null ? null : contacts.get(id);
    }

    /** Índice destino → contacto para los sobres dirigidos a nosotros (horas recientes). */
    private void refreshTokenIndex(long now) {
        long hour = DestinationTokens.epochHour(now);
        if (hour == tokenIndexHour) return;
        tokenIndex.clear();
        for (Contact c : contacts.values()) {
            byte[] k = pairKeys.get(c.id);
            for (long h = hour - TOKEN_PAST_HOURS; h <= hour + TOKEN_FUTURE_HOURS; h++) {
                tokenIndex.put(Hex.encode(DestinationTokens.token(k, me.noisePublic(), h)), c.id);
            }
        }
        tokenIndexHour = hour;
    }

    // ------------------------------------------------------------------ recepción

    private void handleFrame(String linkId, byte[] frame) throws IOException {
        Packet p = PacketCodec.tryDecode(frame, cfg.unboundExtensions);
        if (p == null) return;
        if (p.sender.equals(me.peerId)) return;
        if (dedup.shouldDrop(p.packetId())) return;
        long now = clock.nowMillis();
        if (!isExtensionFrame(p) && !ProtocolConstants.timestampAcceptable(p.timestamp, now)) return;
        handlePacket(linkId, p, now, true);
    }

    /**
     * Las tramas 0x30 son de un solo salto y su reproducción es inocua (ofertas y
     * acuses idempotentes, sobres deduplicados por ID y caducidad), así que no se les
     * aplica la ventana −120/+30 s: dos móviles con relojes desfasados siguen
     * pudiendo intercambiar sobres.
     */
    private boolean isExtensionFrame(Packet p) {
        if (!cfg.unboundExtensions) return false;
        if (p.type == MessageType.UNBOUND_ENVELOPE) return true;
        if (p.type != MessageType.FRAGMENT || p.ttl > 1) return false;
        try {
            return FragmentPayload.decode(p.payload(), true).originalType == MessageType.UNBOUND_ENVELOPE;
        } catch (WireFormatException | IllegalArgumentException e) {
            return false;
        }
    }

    private void handlePacket(String linkId, Packet p, long now, boolean mayRelay) throws IOException {
        boolean forMe = p.recipient != null && p.recipient.equals(me.peerId);
        boolean broadcast = p.recipient == null;
        if (MessageType.isPlainContent(p.type) && !contentAuthentic(p)) return;
        switch (p.type) {
            case MessageType.ANNOUNCE:
                if (!handleAnnounce(p, now)) return;
                break;
            case MessageType.LEAVE:
                if (!handleLeave(p)) return;
                break;
            case MessageType.MESSAGE:
                if (forMe || broadcast) handlePublicMessage(p);
                break;
            case MessageType.NOISE_HANDSHAKE:
                if (forMe) handleHandshake(p, now);
                break;
            case MessageType.NOISE_ENCRYPTED:
                if (forMe) handleEncrypted(p, now);
                break;
            case MessageType.FRAGMENT:
                if (forMe || broadcast) handleFragment(linkId, p, now);
                break;
            case MessageType.UNBOUND_ENVELOPE:
                handleEnvelopeFrame(linkId, p, now);
                return; // salto único: nunca se retransmite
            default:
                break; // REQUEST_SYNC y FILE_TRANSFER: no implementados (ver README)
        }
        if (mayRelay && policy.relayAllowed(now, cfg) && RelayRule.shouldRelay(p, me.peerId)) {
            Packet relayed = RelayRule.decrement(p);
            if (relayed.ttl > 0) sendOnWire(relayed, linkId);
        }
    }

    private boolean contentAuthentic(Packet p) {
        Contact c = contactFor(p.sender);
        PeerEntry pe = peers.get(p.sender);
        byte[] key = c != null ? c.signingKey() : pe != null ? pe.signingKey : null;
        if (c == null && pe == null) return true;
        if (p.signature() != null) return key == null || PacketSigning.verify(p, key);
        int caps = pe != null ? pe.capabilities : Announcement.CAP_SIGNED_PUBLIC;
        return (caps & Announcement.CAP_SIGNED_PUBLIC) == 0;
    }

    private boolean handleAnnounce(Packet p, long now) throws IOException {
        Announcement a;
        try {
            a = Announcement.decode(p.payload());
        } catch (WireFormatException e) {
            return false;
        }
        if (!PeerId.fromNoiseKey(a.noiseKey()).equals(p.sender)) return false;
        if (!PacketSigning.verify(p, a.signingKey())) return false;
        Contact c = contactFor(p.sender);
        if (c != null && !Arrays.equals(c.signingKey(), a.signingKey())) {
            // Cualquiera puede copiar la clave Noise pública de un contacto y firmar con otra
            // clave: no prueba nada, así que no se marca el contacto (evita bloqueos ajenos).
            // El cambio de identidad solo se acepta por QR (addContact).
            return false;
        }
        PeerEntry pe = peers.get(p.sender);
        if (pe != null && !Arrays.equals(pe.signingKey, a.signingKey())) return false;
        if (pe == null) {
            if (peers.size() >= ProtocolConstants.MAX_PEERS) evictOldestPeer();
            pe = new PeerEntry();
            peers.put(p.sender, pe);
        }
        pe.nickname = a.displayNickname();
        pe.noiseKey = a.noiseKey();
        pe.signingKey = a.signingKey();
        pe.capabilities = a.capabilities;
        pe.lastSeen = now;
        return true;
    }

    private void evictOldestPeer() {
        PeerId victim = null;
        long oldest = Long.MAX_VALUE;
        for (Map.Entry<PeerId, PeerEntry> e : peers.entrySet()) {
            if (e.getValue().lastSeen < oldest) {
                oldest = e.getValue().lastSeen;
                victim = e.getKey();
            }
        }
        if (victim != null) peers.remove(victim);
    }

    private boolean handleLeave(Packet p) {
        Contact c = contactFor(p.sender);
        PeerEntry pe = peers.get(p.sender);
        byte[] key = c != null ? c.signingKey() : pe != null ? pe.signingKey : null;
        if (key == null || !PacketSigning.verify(p, key)) return false;
        peers.remove(p.sender);
        return true;
    }

    private void handlePublicMessage(Packet p) {
        PeerEntry pe = peers.get(p.sender);
        String nick = pe == null ? null : pe.nickname;
        String text = Bytes.fromUtf8(p.payload());
        String sender = p.sender.hex();
        events.add(() -> {
            for (MeshListener l : listeners) l.onPublicMessage(sender, nick, text);
        });
    }

    private void handleFragment(String linkId, Packet p, long now) throws IOException {
        FragmentPayload f;
        try {
            f = FragmentPayload.decode(p.payload(), cfg.unboundExtensions);
        } catch (WireFormatException | IllegalArgumentException e) {
            return;
        }
        FragmentReassembler.Reassembled r = reassembler.accept(p.sender, f, now);
        if (r == null) return;
        Packet orig = PacketCodec.tryDecode(r.encoded, cfg.unboundExtensions);
        if (orig == null || orig.type != r.originalType || !orig.sender.equals(p.sender)) return;
        if (orig.type != MessageType.UNBOUND_ENVELOPE && !ProtocolConstants.timestampAcceptable(orig.timestamp, now)) {
            return;
        }
        if (MessageType.isPlainContent(orig.type) && !contentAuthentic(orig)) return;
        if (orig.type == MessageType.FRAGMENT) return;
        if (dedup.shouldDrop(orig.packetId())) return;
        // Los fragmentos ya se retransmiten por separado: el original no se reinunda.
        handlePacket(linkId, orig, now, false);
    }

    // ------------------------------------------------------------------ Noise XX (en vivo)

    private void handleHandshake(Packet p, long now) throws IOException {
        PeerId sender = p.sender;
        Contact c = contactFor(sender);
        if (c == null || c.status != Contact.VERIFIED) return; // Unbound: solo contactos emparejados
        NoiseSession existing = sessions.get(sender);
        if (existing != null && existing.isEstablished()) {
            sessions.remove(sender);
            pendingEncrypted.remove(sender);
        } else if (existing != null && existing.state() == NoiseSession.State.INITIATING
                && p.payloadLength() < NOISE_MSG2_MIN_SIZE) {
            if (me.peerId.compareTo(sender) < 0) return; // el PeerID menor conserva el papel de iniciador
            sessions.remove(sender);
            pendingEncrypted.remove(sender);
        }
        NoiseSession s = sessions.getOrCreate(sender);
        NoiseSession.Step step = s.process(p.payload());
        if (step.failed) {
            sessions.remove(sender);
            return;
        }
        if (step.established) {
            byte[] rs = s.remoteStatic();
            if (rs == null || !PeerId.fromNoiseKey(rs).equals(sender) || !Arrays.equals(rs, c.noiseKey())) {
                sessions.remove(sender);
                pendingEncrypted.remove(sender);
                return;
            }
            if (step.outgoing != null) sendHandshake(sender, step.outgoing, now);
            for (byte[] pt : step.flush) sendEncrypted(sender, s, pt, now);
            List<Buffered> buffered = pendingEncrypted.remove(sender);
            if (buffered != null) {
                for (Buffered b : buffered) decryptAndDispatch(sender, b.packet, s, false, now);
            }
        } else if (step.outgoing != null) {
            sendHandshake(sender, step.outgoing, now);
        }
    }

    private void handleEncrypted(Packet p, long now) throws IOException {
        PeerId sender = p.sender;
        Contact c = contactFor(sender);
        if (c == null) return;
        NoiseSession s = sessions.get(sender);
        if (s == null || !s.isEstablished()) {
            bufferEncrypted(sender, p, now);
            NoiseSession cur = sessions.get(sender);
            if (cur == null || cur.state() == NoiseSession.State.NONE || cur.state() == NoiseSession.State.FAILED) {
                sessions.remove(sender);
                NoiseSession fresh = sessions.getOrCreate(sender);
                sendHandshake(sender, fresh.initiate(), now);
            }
            return;
        }
        decryptAndDispatch(sender, p, s, true, now);
    }

    private void bufferEncrypted(PeerId sender, Packet p, long now) {
        if (!pendingEncrypted.containsKey(sender) && pendingEncrypted.size() >= MAX_PENDING_PEERS) {
            Iterator<PeerId> it = pendingEncrypted.keySet().iterator();
            it.next();
            it.remove();
        }
        List<Buffered> list = pendingEncrypted.computeIfAbsent(sender, k -> new ArrayList<>());
        if (list.size() >= MAX_BUFFERED_ENCRYPTED) list.remove(0);
        list.add(new Buffered(p, now));
    }

    private void decryptAndDispatch(PeerId sender, Packet p, NoiseSession s, boolean resetOnFailure, long now)
            throws IOException {
        byte[] pt;
        try {
            pt = s.decrypt(p.payload());
        } catch (CryptoException e) {
            if (!resetOnFailure) return;
            sessions.remove(sender);
            pendingEncrypted.remove(sender);
            NoiseSession fresh = sessions.getOrCreate(sender);
            sendHandshake(sender, fresh.initiate(), now);
            return;
        }
        NoisePayload np;
        try {
            np = NoisePayload.decode(pt);
        } catch (WireFormatException e) {
            return;
        }
        Contact c = contactFor(sender);
        if (c == null) return;
        switch (np.type) {
            case NoisePayload.PRIVATE_MESSAGE: {
                PrivateMessage pm;
                try {
                    pm = PrivateMessage.decode(np.body());
                } catch (WireFormatException e) {
                    return;
                }
                if (firstLiveDelivery(pm.messageId, now)) {
                    if (cfg.unboundExtensions && Hex.isHex(pm.messageId, 32)) {
                        // Emisor Unbound: además del DELIVERED en vivo, recibo autenticado
                        // diferido por si la sesión cae antes de que llegue.
                        queueReceipt(c, Hex.decode(pm.messageId), now);
                    }
                    byte[] body = Bytes.utf8(pm.content);
                    long sentAt = pm.originalTimestamp != null ? pm.originalTimestamp : p.timestamp;
                    String cid = c.id;
                    String mid = pm.messageId;
                    events.add(() -> {
                        for (MeshListener l : listeners) l.onMessage(cid, mid, body, sentAt);
                    });
                }
                byte[] ack = new NoisePayload(NoisePayload.DELIVERED, Bytes.utf8(pm.messageId)).encode();
                sendEncrypted(sender, s, ack, now);
                break;
            }
            case NoisePayload.DELIVERED:
                markDelivered(Bytes.fromUtf8(np.body()), c.id, now);
                break;
            default:
                break; // READ_RECEIPT, FILE_TRANSFER y reservados: sin efecto en el núcleo
        }
    }

    /** true si el ID no se había entregado (los ID hex comparten espacio con los sobres). */
    private boolean firstLiveDelivery(String messageId, long now) throws IOException {
        if (Hex.isHex(messageId, 32)) {
            String id = messageId.toLowerCase(java.util.Locale.ROOT);
            if (seen.contains(id)) return false;
            seen.add(id, now + Envelope.MAX_LIFETIME_MS);
            return true;
        }
        if (liveSeen.contains(messageId)) return false;
        liveSeen.add(messageId);
        while (liveSeen.size() > ProtocolConstants.DEDUP_CAPACITY) liveSeen.remove(liveSeen.iterator().next());
        return true;
    }

    private void sendLive(Contact c, String idHex, String text, long now) {
        PeerId pid = c.peerId();
        PeerEntry pe = peers.get(pid);
        if (pe == null || now - pe.lastSeen > ProtocolConstants.PEER_TIMEOUT_MS) return;
        byte[] pt = new NoisePayload(NoisePayload.PRIVATE_MESSAGE, new PrivateMessage(idHex, text, now).encode()).encode();
        NoiseSession s = sessions.getOrCreate(pid);
        switch (s.state()) {
            case ESTABLISHED:
                sendEncrypted(pid, s, pt, now);
                break;
            case INITIATING:
            case RESPONDING:
                s.queuePending(pt);
                break;
            default: {
                if (s.state() == NoiseSession.State.FAILED) {
                    sessions.remove(pid);
                    s = sessions.getOrCreate(pid);
                }
                byte[] m1 = s.initiate();
                s.queuePending(pt);
                sendHandshake(pid, m1, now);
            }
        }
    }

    private void sendHandshake(PeerId to, byte[] msg, long now) {
        sendOwn(Packet.directed(MessageType.NOISE_HANDSHAKE, me.peerId, to, msg, ProtocolConstants.DEFAULT_TTL, now));
    }

    private void sendEncrypted(PeerId to, NoiseSession s, byte[] plaintext, long now) {
        sendOwn(Packet.directed(MessageType.NOISE_ENCRYPTED, me.peerId, to, s.encrypt(plaintext),
                ProtocolConstants.DEFAULT_TTL, now));
    }

    private void announce() {
        long now = clock.nowMillis();
        String nick = cfg.nickname == null || cfg.nickname.isBlank() ? ProtocolConstants.FALLBACK_NICKNAME : cfg.nickname;
        Announcement a = new Announcement(nick, me.noisePublic(), me.signingPublic(), null, Announcement.CAP_SIGNED_PUBLIC);
        Packet p = Packet.broadcast(MessageType.ANNOUNCE, me.peerId, a.encode(), ProtocolConstants.DEFAULT_TTL, now);
        sendOwn(PacketSigning.sign(p, me.signingSeed()));
        lastAnnounce = now;
    }

    private boolean discoveryActive(long now) {
        return discoveryEnabled && now < discoveryUntil;
    }

    // ------------------------------------------------------------------ salida al cable

    private void sendOwn(Packet p) {
        dedup.shouldDrop(p.packetId());
        sendOnWire(p, null);
    }

    /** Envía a todos los enlaces (menos {@code exclude}), fragmentando según el enlace. */
    private void sendOnWire(Packet p, String exclude) {
        byte[] encoded = PacketCodec.encode(p);
        List<byte[]> fragments = null;
        for (LinkState ls : links.values()) {
            if (ls.link.id().equals(exclude)) continue;
            if (encoded.length <= ls.threshold(cfg)) {
                outbox.add(new Outgoing(ls.link, encoded));
            } else {
                if (fragments == null) fragments = Fragmenter.wireFrames(p, 0, random);
                for (byte[] f : fragments) outbox.add(new Outgoing(ls.link, f));
            }
        }
    }

    /** Trama de la extensión: solo a un enlace, TTL 1 y emisor efímero por enlace. */
    private void sendExtension(LinkState ls, byte[] payload) {
        Packet p = Packet.broadcast(MessageType.UNBOUND_ENVELOPE, ls.hopId, payload, 1, clock.nowMillis());
        dedup.shouldDrop(p.packetId());
        for (byte[] f : Fragmenter.wireFrames(p, ls.threshold(cfg), random)) outbox.add(new Outgoing(ls.link, f));
    }

    // ------------------------------------------------------------------ extensión 0x30

    private void handleEnvelopeFrame(String linkId, Packet p, long now) throws IOException {
        LinkState ls = links.get(linkId);
        if (ls == null || !cfg.unboundExtensions) return;
        LinkFrame f;
        try {
            f = LinkFrame.decode(p.payload());
        } catch (WireFormatException | IllegalArgumentException e) {
            return;
        }
        switch (f.subtype) {
            case LinkFrame.OFFER:
                handleOffer(ls, f.offers, now);
                break;
            case LinkFrame.REQUEST:
                for (byte[] id : f.ids) {
                    QueueItem q = queue.get(Hex.encode(id));
                    if (q != null && eligible(q, ls, now)) sendExtension(ls, LinkFrame.envelope(q.envelope));
                }
                break;
            case LinkFrame.ENVELOPE: {
                int code = acceptEnvelope(linkId, f.envelope, now);
                sendExtension(ls, LinkFrame.hopAck(List.of(f.envelope.id()), List.of(code)));
                break;
            }
            case LinkFrame.HOP_ACK:
                for (int i = 0; i < f.ids.size(); i++) handleHopAck(linkId, Hex.encode(f.ids.get(i)), f.ackCodes.get(i)[0], now);
                break;
            default:
                break;
        }
    }

    private void handleOffer(LinkState ls, List<LinkFrame.OfferEntry> offers, long now) {
        refreshTokenIndex(now);
        List<byte[]> request = new ArrayList<>();
        List<byte[]> ackIds = new ArrayList<>();
        List<Integer> ackCodes = new ArrayList<>();
        for (LinkFrame.OfferEntry e : offers) {
            String idHex = Hex.encode(e.id);
            int code;
            if (seen.contains(idHex) || queue.get(idHex) != null) {
                code = LinkFrame.ACK_DUPLICATE;
            } else if (!validLifetime(e.expiresAt, now) || e.hopsLeft < 1 || e.hopsLeft > Envelope.MAX_HOPS
                    || e.ciphertextLength > Envelope.MAX_CIPHERTEXT) {
                code = LinkFrame.ACK_REJECTED_INVALID;
            } else if (tokenIndex.containsKey(Hex.encode(e.token))) {
                request.add(e.id);
                continue;
            } else if (policy.relayAllowed(now, cfg) && e.hopsLeft > 1
                    && queue.canAcceptRelay(Envelope.HEADER_SIZE + 3 + e.ciphertextLength, ls.link.id(), cfg,
                    policy.quotaBytes) == StoreForwardQueue.Admission.ACCEPTED) {
                request.add(e.id);
                continue;
            } else {
                code = LinkFrame.ACK_REJECTED_POLICY;
            }
            ackIds.add(e.id);
            ackCodes.add(code);
        }
        if (!request.isEmpty()) sendExtension(ls, LinkFrame.request(request));
        if (!ackIds.isEmpty()) sendExtension(ls, LinkFrame.hopAck(ackIds, ackCodes));
    }

    private boolean validLifetime(long expiresAt, long now) {
        return expiresAt > now && expiresAt - now <= Envelope.MAX_LIFETIME_MS + cfg.maxClockSkewMs;
    }

    /** Valida y procesa un sobre recibido. Devuelve el código de HOP_ACK. */
    private int acceptEnvelope(String linkId, Envelope env, long now) throws IOException {
        if (!validLifetime(env.expiresAt, now)) return LinkFrame.ACK_REJECTED_INVALID;
        if (env.hopsLeft < 1 || env.hopsLeft > env.maxHops) return LinkFrame.ACK_REJECTED_INVALID;
        String idHex = env.idHex();
        if (seen.contains(idHex) || queue.get(idHex) != null) return LinkFrame.ACK_DUPLICATE;
        refreshTokenIndex(now);
        String contactId = tokenIndex.get(Hex.encode(env.token()));
        if (contactId != null) return acceptForMe(contacts.get(contactId), env, now);
        if (!policy.relayAllowed(now, cfg) || env.hopsLeft <= 1) return LinkFrame.ACK_REJECTED_POLICY;
        QueueItem item = new QueueItem(QueueItem.RELAY, env.withHopsLeft(env.hopsLeft - 1), linkId, "", now);
        List<QueueItem> evicted = new ArrayList<>();
        if (queue.admit(item, cfg, policy.quotaBytes, evicted) != StoreForwardQueue.Admission.ACCEPTED) {
            return LinkFrame.ACK_REJECTED_POLICY;
        }
        try {
            store.write(item.key(), item.encode());
            seen.add(idHex, env.expiresAt);
        } catch (IOException e) {
            queue.remove(idHex);
            throw e;
        }
        item.answeredBy.add(linkId);
        offerAll();
        return LinkFrame.ACK_ACCEPTED;
    }

    private int acceptForMe(Contact c, Envelope env, long now) throws IOException {
        EnvelopeCrypto.Opened o;
        try {
            o = EnvelopeCrypto.open(me.noiseKeyPair(), env);
        } catch (CryptoException e) {
            // Byte alterado, cabecera manipulada o clave equivocada: se descarta sin
            // marcarlo como visto (una copia falsa no debe bloquear la auténtica).
            return LinkFrame.ACK_REJECTED_INVALID;
        }
        if (c.status != Contact.VERIFIED || !Arrays.equals(o.senderStatic, c.noiseKey())) {
            // El token de destino es observable: un tercero puede reutilizarlo con su propia
            // clave. Noise X autentica la clave del emisor y no coincide con la fijada:
            // se rechaza sin marcar el ID como visto.
            return LinkFrame.ACK_REJECTED_INVALID;
        }
        String idHex = env.idHex();
        seen.add(idHex, env.expiresAt); // persistido antes de entregar: una sola copia aunque reiniciemos
        if (o.kind == EnvelopeCrypto.KIND_MESSAGE) {
            String cid = c.id;
            byte[] body = o.body;
            long sentAt = o.time;
            events.add(() -> {
                for (MeshListener l : listeners) l.onMessage(cid, idHex, body, sentAt);
            });
            queueReceipt(c, env.id(), now);
            offerAll();
        } else if (o.kind == EnvelopeCrypto.KIND_RECEIPT) {
            markDelivered(Hex.encode(o.refId), c.id, now);
        }
        return LinkFrame.ACK_ACCEPTED;
    }

    private void handleHopAck(String linkId, String idHex, int code, long now) throws IOException {
        QueueItem q = queue.get(idHex);
        if (q == null) return;
        if (code == LinkFrame.ACK_REJECTED_POLICY) {
            // Sin consentimiento, sin cuota o con batería baja: se reintenta mucho más tarde.
            LinkState ls = links.get(linkId);
            if (ls != null) ls.offeredAt.put(idHex, now + cfg.policyRetryMs);
            return;
        }
        q.answeredBy.add(linkId);
        boolean accepted = code == LinkFrame.ACK_ACCEPTED || code == LinkFrame.ACK_DUPLICATE;
        if (accepted && q.kind == QueueItem.OWN_MESSAGE) setState(idHex, MessageState.RELAY_ACCEPTED, now);
    }

    private void markDelivered(String idHex, String contactId, long now) throws IOException {
        OutboundRecord r = outbound.get(idHex);
        if (r == null || !r.contactId.equals(contactId)) return;
        setState(idHex, MessageState.DELIVERED, now);
        QueueItem q = queue.remove(idHex);
        if (q != null) store.delete(q.key());
    }

    /** Transiciones válidas: QUEUED → RELAY_ACCEPTED → DELIVERED; caducado o cancelado al final. */
    private void setState(String idHex, int state, long now) throws IOException {
        OutboundRecord r = outbound.get(idHex);
        if (r == null || r.state == state) return;
        if (r.state == MessageState.DELIVERED) return;
        if (state == MessageState.RELAY_ACCEPTED && r.state != MessageState.QUEUED) return;
        if (r.state == MessageState.REJECTED && state != MessageState.DELIVERED) return;
        r.state = state;
        r.updatedAt = now;
        store.write(r.key(), r.encode());
        events.add(() -> {
            for (MeshListener l : listeners) l.onMessageState(idHex, state);
        });
    }

    // ------------------------------------------------------------------ ofertas y caducidad

    private boolean eligible(QueueItem q, LinkState ls, long now) {
        if (q.envelope.expiresAt <= now || q.envelope.hopsLeft < 1) return false;
        if (q.kind == QueueItem.RELAY) {
            return policy.relayAllowed(now, cfg) && !q.neighbour.equals(ls.link.id());
        }
        return true;
    }

    private void offerAll() {
        if (!cfg.unboundExtensions) return;
        long now = clock.nowMillis();
        for (LinkState ls : links.values()) {
            List<LinkFrame.OfferEntry> batch = new ArrayList<>();
            for (QueueItem q : queue.all()) {
                if (!eligible(q, ls, now) || q.answeredBy.contains(ls.link.id())) continue;
                String idHex = q.envelope.idHex();
                Long last = ls.offeredAt.get(idHex);
                if (last != null && now - last < cfg.offerRetryMs) continue;
                ls.offeredAt.put(idHex, now);
                Envelope e = q.envelope;
                batch.add(new LinkFrame.OfferEntry(e.id(), e.token(), e.ciphertextLength(), e.expiresAt, e.hopsLeft));
                if (batch.size() == LinkFrame.MAX_ITEMS) {
                    sendExtension(ls, LinkFrame.offer(batch));
                    batch = new ArrayList<>();
                }
            }
            if (!batch.isEmpty()) sendExtension(ls, LinkFrame.offer(batch));
        }
    }

    private void expire(long now) throws IOException {
        for (QueueItem q : queue.all()) {
            if (q.envelope.expiresAt <= now) dropItem(q, MessageState.EXPIRED);
        }
        if (!policy.consentActive(now)) purgeRelayItems();
        Iterator<Map.Entry<String, OutboundRecord>> it = outbound.entrySet().iterator();
        while (it.hasNext()) {
            OutboundRecord r = it.next().getValue();
            if (r.expiresAt <= now && (r.state == MessageState.QUEUED || r.state == MessageState.RELAY_ACCEPTED)) {
                setState(r.id, MessageState.EXPIRED, now);
            }
            if (r.expiresAt + cfg.stateRetentionMs <= now) {
                store.delete(r.key());
                it.remove();
            }
        }
        seen.purge(now);
        reassembler.cleanup(now);
        pendingEncrypted.values().removeIf(list -> {
            list.removeIf(b -> now - b.at > BUFFERED_TTL_MS);
            return list.isEmpty();
        });
        peers.values().removeIf(pe -> now - pe.lastSeen > ProtocolConstants.PEER_TIMEOUT_MS);
        for (LinkState ls : links.values()) ls.offeredAt.keySet().removeIf(k -> queue.get(k) == null);
    }

    private void dropItem(QueueItem q, int ownState) throws IOException {
        queue.remove(q.envelope.idHex());
        store.delete(q.key());
        if (q.kind == QueueItem.OWN_MESSAGE) setState(q.envelope.idHex(), ownState, clock.nowMillis());
    }

    private void purgeRelayItems() throws IOException {
        for (QueueItem q : queue.all()) if (!q.isOwn()) dropItem(q, MessageState.REJECTED);
    }

    /** Si la cuota baja, se descartan primero los sobres ajenos que caducan antes. */
    private void shrinkRelayItems(long quota) throws IOException {
        if (queue.relayBytes() <= quota) return;
        List<QueueItem> relays = new ArrayList<>();
        for (QueueItem q : queue.all()) if (!q.isOwn()) relays.add(q);
        relays.sort(java.util.Comparator.comparingLong(q -> q.envelope.expiresAt));
        for (QueueItem q : relays) {
            if (queue.relayBytes() <= quota) break;
            dropItem(q, MessageState.REJECTED);
        }
    }

    private void purgeOwnItemsFor(String contactId) throws IOException {
        for (QueueItem q : queue.all()) {
            if (q.isOwn() && q.contactId.equals(contactId)) dropItem(q, MessageState.REJECTED);
        }
        for (OutboundRecord r : new ArrayList<>(outbound.values())) {
            if (r.contactId.equals(contactId) && (r.state == MessageState.QUEUED || r.state == MessageState.RELAY_ACCEPTED)) {
                setState(r.id, MessageState.REJECTED, clock.nowMillis());
            }
        }
    }

    // ------------------------------------------------------------------ bloqueo

    private <T> T locked(Body<T> body) {
        try {
            return lockedChecked(body);
        } catch (MeshException e) {
            throw new IllegalStateException(e.reason + ": " + e.getMessage(), e);
        }
    }

    private <T> T lockedChecked(Body<T> body) throws MeshException {
        T result;
        List<Outgoing> out;
        List<Runnable> ev;
        Exception failure = null;
        synchronized (lock) {
            T r = null;
            try {
                r = body.run();
            } catch (Exception e) {
                failure = e;
            }
            result = r;
            out = new ArrayList<>(outbox);
            outbox.clear();
            ev = new ArrayList<>(events);
            events.clear();
        }
        for (Outgoing o : out) o.link.send(o.frame);
        for (Runnable r : ev) r.run();
        if (failure instanceof MeshException) throw (MeshException) failure;
        if (failure instanceof IOException) {
            throw new MeshException(MeshException.Reason.STORAGE, "error de almacenamiento", failure);
        }
        if (failure instanceof RuntimeException) throw (RuntimeException) failure;
        if (failure != null) throw new IllegalStateException(failure);
        return result;
    }
}
