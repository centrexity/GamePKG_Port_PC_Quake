// Quake UDP control & datagram protocol (net.h, net_dgrm.c) wired to GamePKG's
// signed UDP service (`gamepkg::network` ops 8, 10, 11, 12, 13) with clean
// offline fallback when networking is disabled (`Err(-4)`).

use crate::qmath::{cstr_from_fixed, format_i32};

pub const QNET_OP_CLOSE: u32 = 8;
pub const QNET_OP_UDP_BIND: u32 = 10;
pub const QNET_OP_UDP_RECV: u32 = 11;
pub const QNET_OP_UDP_SEND: u32 = 12;
pub const QNET_OP_LOCAL_ADDR: u32 = 13;

pub const QNET_ERR_BUSY: i32 = -2;
pub const QNET_ERR_DENIED: i32 = -4;

pub const QNET_PROTOCOL_VERSION: u8 = 3;
pub const QNET_FLAG_LENGTH_MASK: u32 = 0x0000_ffff;
pub const QNET_FLAG_DATA: u32 = 0x0001_0000;
pub const QNET_FLAG_ACK: u32 = 0x0002_0000;
pub const QNET_FLAG_EOM: u32 = 0x0008_0000;
pub const QNET_FLAG_UNRELIABLE: u32 = 0x0010_0000;
pub const QNET_FLAG_CTL: u32 = 0x8000_0000;

pub const CCREQ_CONNECT: u8 = 0x01;
pub const CCREQ_SERVER_INFO: u8 = 0x02;
pub const CCREP_ACCEPT: u8 = 0x81;
pub const CCREP_REJECT: u8 = 0x82;
pub const CCREP_SERVER_INFO: u8 = 0x83;

pub const QNET_MAX_PACKET: usize = 1400;

pub struct QNetPeer {
    pub raw: [u8; 32],
}

impl QNetPeer {
    pub fn ipv4(ip: [u8; 4], port: u16) -> QNetPeer {
        let mut raw = [0u8; 32];
        raw[0] = 4;
        raw[2] = (port & 0xff) as u8;
        raw[3] = (port >> 8) as u8;
        raw[4] = ip[0];
        raw[5] = ip[1];
        raw[6] = ip[2];
        raw[7] = ip[3];
        QNetPeer { raw: raw }
    }

    pub fn from_bytes(raw: [u8; 32]) -> QNetPeer {
        QNetPeer { raw: raw }
    }

    pub fn peer_port(&self) -> u16 {
        u16::from_le_bytes([self.raw[2], self.raw[3]])
    }

    pub fn ipv4_octets(&self) -> [u8; 4] {
        [self.raw[4], self.raw[5], self.raw[6], self.raw[7]]
    }

    pub fn parse_ipv4_port(text: &str) -> Option<QNetPeer> {
        let b = text.as_bytes();
        let mut octets = [0u8; 4];
        let mut oct_idx: usize = 0;
        let mut cur: u32 = 0;
        let mut has_digit = false;
        let mut i: usize = 0;
        let mut parsed_port: u16 = 26000;

        while i < b.len() {
            let ch = b[i];
            if ch >= b'0' && ch <= b'9' {
                cur = cur * 10 + ((ch - b'0') as u32);
                has_digit = true;
            } else if ch == b'.' {
                if !has_digit || oct_idx >= 3 || cur > 255 {
                    return None;
                }
                octets[oct_idx] = cur as u8;
                oct_idx = oct_idx + 1;
                cur = 0;
                has_digit = false;
            } else if ch == b':' {
                if !has_digit || oct_idx != 3 || cur > 255 {
                    return None;
                }
                octets[3] = cur as u8;
                oct_idx = 4;
                i = i + 1;
                let mut pval: u32 = 0;
                let mut p_digits = false;
                while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
                    pval = pval * 10 + ((b[i] - b'0') as u32);
                    p_digits = true;
                    i = i + 1;
                }
                if !p_digits || pval > 65535 {
                    return None;
                }
                parsed_port = pval as u16;
                break;
            } else {
                return None;
            }
            i = i + 1;
        }
        if oct_idx == 3 && has_digit && cur <= 255 {
            octets[3] = cur as u8;
            oct_idx = 4;
        }
        if oct_idx != 4 {
            return None;
        }
        Some(QNetPeer::ipv4(octets, parsed_port))
    }

    pub fn format_ipv4(&self) -> String {
        let mut s = String::new();
        s.push_str(&format_i32(self.raw[4] as i32));
        s.push('.');
        s.push_str(&format_i32(self.raw[5] as i32));
        s.push('.');
        s.push_str(&format_i32(self.raw[6] as i32));
        s.push('.');
        s.push_str(&format_i32(self.raw[7] as i32));
        s.push(':');
        s.push_str(&format_i32(self.peer_port() as i32));
        s
    }
}

pub enum QNetPacketKind {
    CONTROL,
    RELIABLE,
    ACK,
    UNRELIABLE,
}

pub struct QNetPacket {
    pub kind: QNetPacketKind,
    pub peer: QNetPeer,
    pub sequence: u32,
    pub payload: Vec<u8>,
}

pub struct QNetSocket {
    pub handle: u32,
    pub local_port: u16,
    pub open: bool,
}

impl QNetSocket {
    pub fn bind(bind_addr: &str) -> Result<QNetSocket, i32> {
        let mut reply = [0u8; 4];
        let n = crate::gamepkg::network(QNET_OP_UDP_BIND, bind_addr.as_bytes(), &mut reply)?;
        if n < 4 {
            return Err(-1);
        }
        let handle = u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]);
        let mut local_port: u16 = 0;
        let mut addr_reply = [0u8; 32];
        let req = u32::to_le_bytes(handle);
        if let Ok(an) = crate::gamepkg::network(QNET_OP_LOCAL_ADDR, &req, &mut addr_reply) {
            if an >= 32 {
                local_port = u16::from_le_bytes([addr_reply[2], addr_reply[3]]);
            }
        }
        Ok(QNetSocket {
            handle: handle,
            local_port: local_port,
            open: true,
        })
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        let req = u32::to_le_bytes(self.handle);
        let mut reply = [0u8; 4];
        let _ = crate::gamepkg::network(QNET_OP_CLOSE, &req, &mut reply);
        self.open = false;
    }

    pub fn send_raw(&self, peer: &QNetPeer, packet: &[u8]) -> Result<usize, i32> {
        if !self.open {
            return Err(-3);
        }
        let mut req: Vec<u8> = Vec::with_capacity(36 + packet.len());
        req.extend_from_slice(&u32::to_le_bytes(self.handle));
        req.extend_from_slice(&peer.raw);
        req.extend_from_slice(packet);
        let mut reply = [0u8; 4];
        let n = crate::gamepkg::network(QNET_OP_UDP_SEND, &req, &mut reply)?;
        if n < 4 {
            return Err(-1);
        }
        Ok(u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]) as usize)
    }

    pub fn send_control(&self, peer: &QNetPeer, body: &[u8]) -> Result<usize, i32> {
        let total = 4 + body.len();
        let header = QNET_FLAG_CTL | ((total as u32) & QNET_FLAG_LENGTH_MASK);
        let mut pkt: Vec<u8> = Vec::with_capacity(total);
        pkt.extend_from_slice(&u32::to_be_bytes(header));
        pkt.extend_from_slice(body);
        self.send_raw(peer, &pkt)
    }

    pub fn send_control_connect(&self, peer: &QNetPeer) -> Result<usize, i32> {
        let mut body: Vec<u8> = Vec::new();
        body.push(CCREQ_CONNECT);
        body.extend_from_slice(b"QUAKE\0");
        body.push(QNET_PROTOCOL_VERSION);
        self.send_control(peer, &body)
    }

    pub fn send_control_accept(&self, peer: &QNetPeer, data_port: u16) -> Result<usize, i32> {
        let mut body: Vec<u8> = Vec::new();
        body.push(CCREP_ACCEPT);
        body.extend_from_slice(&i32::to_le_bytes(data_port as i32));
        self.send_control(peer, &body)
    }

    pub fn send_control_reject(&self, peer: &QNetPeer, reason: &str) -> Result<usize, i32> {
        let mut body: Vec<u8> = Vec::new();
        body.push(CCREP_REJECT);
        body.extend_from_slice(reason.as_bytes());
        body.push(0);
        self.send_control(peer, &body)
    }

    pub fn send_control_server_info_req(&self, peer: &QNetPeer) -> Result<usize, i32> {
        let mut body: Vec<u8> = Vec::new();
        body.push(CCREQ_SERVER_INFO);
        body.extend_from_slice(b"QUAKE\0");
        body.push(QNET_PROTOCOL_VERSION);
        self.send_control(peer, &body)
    }

    pub fn send_control_server_info_rep(
        &self,
        peer: &QNetPeer,
        address: &str,
        hostname: &str,
        mapname: &str,
        cur_players: u8,
        max_players: u8,
    ) -> Result<usize, i32> {
        let mut body: Vec<u8> = Vec::new();
        body.push(CCREP_SERVER_INFO);
        body.extend_from_slice(address.as_bytes());
        body.push(0);
        body.extend_from_slice(hostname.as_bytes());
        body.push(0);
        body.extend_from_slice(mapname.as_bytes());
        body.push(0);
        body.push(cur_players);
        body.push(max_players);
        body.push(QNET_PROTOCOL_VERSION);
        self.send_control(peer, &body)
    }

    pub fn send_reliable(&self, peer: &QNetPeer, seq: u32, payload: &[u8]) -> Result<usize, i32> {
        let total = 8 + payload.len();
        let header = QNET_FLAG_DATA | QNET_FLAG_EOM | ((total as u32) & QNET_FLAG_LENGTH_MASK);
        let mut pkt: Vec<u8> = Vec::with_capacity(total);
        pkt.extend_from_slice(&u32::to_be_bytes(header));
        pkt.extend_from_slice(&u32::to_be_bytes(seq));
        pkt.extend_from_slice(payload);
        self.send_raw(peer, &pkt)
    }

    pub fn send_ack(&self, peer: &QNetPeer, seq: u32) -> Result<usize, i32> {
        let header = QNET_FLAG_ACK | 8;
        let mut pkt: Vec<u8> = Vec::with_capacity(8);
        pkt.extend_from_slice(&u32::to_be_bytes(header));
        pkt.extend_from_slice(&u32::to_be_bytes(seq));
        self.send_raw(peer, &pkt)
    }

    pub fn send_unreliable(&self, peer: &QNetPeer, seq: u32, payload: &[u8]) -> Result<usize, i32> {
        let total = 8 + payload.len();
        let header = QNET_FLAG_UNRELIABLE | ((total as u32) & QNET_FLAG_LENGTH_MASK);
        let mut pkt: Vec<u8> = Vec::with_capacity(total);
        pkt.extend_from_slice(&u32::to_be_bytes(header));
        pkt.extend_from_slice(&u32::to_be_bytes(seq));
        pkt.extend_from_slice(payload);
        self.send_raw(peer, &pkt)
    }

    pub fn poll_packet(&self) -> Result<Option<QNetPacket>, i32> {
        if !self.open {
            return Ok(None);
        }
        let req = u32::to_le_bytes(self.handle);
        let mut reply: Vec<u8> = Vec::new();
        reply.resize(32 + QNET_MAX_PACKET, 0u8);
        let n = match crate::gamepkg::network(QNET_OP_UDP_RECV, &req, &mut reply) {
            Ok(bytes) => bytes,
            Err(code) => {
                if code == QNET_ERR_BUSY {
                    return Ok(None);
                }
                return Err(code);
            }
        };
        if n < 36 {
            return Ok(None);
        }
        let mut peer_raw = [0u8; 32];
        peer_raw.copy_from_slice(&reply[0..32]);
        let peer = QNetPeer::from_bytes(peer_raw);

        let pkt = &reply[32..n];
        let header = u32::from_be_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]);
        let pkt_len = (header & QNET_FLAG_LENGTH_MASK) as usize;
        if pkt_len < 4 || pkt_len > pkt.len() {
            return Ok(None);
        }
        let flags = header & !QNET_FLAG_LENGTH_MASK;

        if (flags & QNET_FLAG_CTL) != 0 {
            let mut payload = Vec::new();
            payload.extend_from_slice(&pkt[4..pkt_len]);
            return Ok(Some(QNetPacket {
                kind: QNetPacketKind::CONTROL,
                peer: peer,
                sequence: 0,
                payload: payload,
            }));
        }

        if pkt_len < 8 {
            return Ok(None);
        }
        let seq = u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
        let mut payload = Vec::new();
        payload.extend_from_slice(&pkt[8..pkt_len]);

        let kind = if (flags & QNET_FLAG_ACK) != 0 {
            QNetPacketKind::ACK
        } else if (flags & QNET_FLAG_UNRELIABLE) != 0 {
            QNetPacketKind::UNRELIABLE
        } else {
            QNetPacketKind::RELIABLE
        };

        Ok(Some(QNetPacket {
            kind: kind,
            peer: peer,
            sequence: seq,
            payload: payload,
        }))
    }
}

pub enum QNetState {
    OFFLINE,
    CONNECTING,
    CONNECTED,
    LISTENING,
}

pub struct QNetSession {
    pub state: QNetState,
    pub socket: Option<QNetSocket>,
    pub remote_peer: Option<QNetPeer>,
    pub denied_by_host: bool,
    pub send_reliable_seq: u32,
    pub send_unreliable_seq: u32,
    pub last_acked_seq: u32,
    pub recv_reliable_seq: u32,
    pub last_status: String,
    pub incoming_messages: Vec<Vec<u8>>,
}

impl QNetSession {
    pub fn new() -> QNetSession {
        QNetSession {
            state: QNetState::OFFLINE,
            socket: None,
            remote_peer: None,
            denied_by_host: false,
            send_reliable_seq: 0,
            send_unreliable_seq: 0,
            last_acked_seq: 0,
            recv_reliable_seq: 0,
            last_status: String::from("Offline"),
            incoming_messages: Vec::new(),
        }
    }

    pub fn disconnect(&mut self) {
        if let Some(sock) = &mut self.socket {
            sock.close();
        }
        self.socket = None;
        self.remote_peer = None;
        self.state = QNetState::OFFLINE;
        self.last_status = String::from("Offline");
        self.incoming_messages.clear();
    }

    pub fn start_listen(&mut self, bind_addr: &str) -> bool {
        self.disconnect();
        match QNetSocket::bind(bind_addr) {
            Ok(sock) => {
                let mut msg = String::from("UDP listening on port ");
                msg.push_str(&format_i32(sock.local_port as i32));
                self.last_status = msg;
                self.socket = Some(sock);
                self.state = QNetState::LISTENING;
                self.denied_by_host = false;
                true
            }
            Err(code) => {
                self.denied_by_host = code == QNET_ERR_DENIED;
                self.last_status = if self.denied_by_host {
                    String::from("Network disabled by GamePKG permissions (offline mode)")
                } else {
                    String::from("UDP bind failed")
                };
                false
            }
        }
    }

    pub fn connect(&mut self, remote_addr: &str) -> bool {
        self.disconnect();
        let peer = match QNetPeer::parse_ipv4_port(remote_addr) {
            Some(p) => p,
            None => {
                self.last_status = String::from("Invalid IPv4:port address");
                return false;
            }
        };
        let sock = match QNetSocket::bind("0.0.0.0:0") {
            Ok(s) => s,
            Err(code) => {
                self.denied_by_host = code == QNET_ERR_DENIED;
                self.last_status = if self.denied_by_host {
                    String::from("Network disabled by GamePKG permissions (offline mode)")
                } else {
                    String::from("UDP bind failed")
                };
                return false;
            }
        };
        if sock.send_control_connect(&peer).is_err() {
            let mut s = sock;
            s.close();
            self.last_status = String::from("Failed to send CCREQ_CONNECT");
            return false;
        }
        self.socket = Some(sock);
        self.remote_peer = Some(peer);
        self.state = QNetState::CONNECTING;
        self.denied_by_host = false;
        self.last_status = String::from("Connecting...");
        true
    }

    pub fn send_reliable_msg(&mut self, payload: &[u8]) -> bool {
        let sock = match &self.socket {
            Some(s) => s,
            None => return false,
        };
        let peer = match &self.remote_peer {
            Some(p) => p,
            None => return false,
        };
        self.send_reliable_seq = self.send_reliable_seq.wrapping_add(1);
        sock.send_reliable(peer, self.send_reliable_seq, payload).is_ok()
    }

    pub fn send_unreliable_msg(&mut self, payload: &[u8]) -> bool {
        let sock = match &self.socket {
            Some(s) => s,
            None => return false,
        };
        let peer = match &self.remote_peer {
            Some(p) => p,
            None => return false,
        };
        self.send_unreliable_seq = self.send_unreliable_seq.wrapping_add(1);
        sock.send_unreliable(peer, self.send_unreliable_seq, payload).is_ok()
    }

    pub fn poll(&mut self, hostname: &str, mapname: &str) {
        let mut guard: usize = 0;
        while guard < 32 {
            let pkt_res = match &self.socket {
                Some(s) => s.poll_packet(),
                None => return,
            };
            let pkt = match pkt_res {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(code) => {
                    if code == QNET_ERR_DENIED {
                        self.denied_by_host = true;
                        self.disconnect();
                    }
                    break;
                }
            };
            guard = guard + 1;

            match pkt.kind {
                QNetPacketKind::CONTROL => {
                    if pkt.payload.is_empty() {
                        continue;
                    }
                    let op = pkt.payload[0];
                    if op == CCREQ_CONNECT {
                        if let Some(sock) = &self.socket {
                            let port = sock.local_port;
                            let _ = sock.send_control_accept(&pkt.peer, port);
                            self.remote_peer = Some(pkt.peer);
                            self.state = QNetState::CONNECTED;
                            self.last_status = String::from("Client connected");
                        }
                    } else if op == CCREQ_SERVER_INFO {
                        if let Some(sock) = &self.socket {
                            let mut addr_str = String::from("127.0.0.1:");
                            addr_str.push_str(&format_i32(sock.local_port as i32));
                            let _ = sock.send_control_server_info_rep(
                                &pkt.peer, &addr_str, hostname, mapname, 1, 8,
                            );
                        }
                    } else if op == CCREP_ACCEPT && pkt.payload.len() >= 5 {
                        let new_port = i32::from_le_bytes([
                            pkt.payload[1],
                            pkt.payload[2],
                            pkt.payload[3],
                            pkt.payload[4],
                        ]) as u16;
                        let ip = pkt.peer.ipv4_octets();
                        self.remote_peer = Some(QNetPeer::ipv4(ip, new_port));
                        self.state = QNetState::CONNECTED;
                        self.last_status = String::from("Connected to server");
                    } else if op == CCREP_REJECT {
                        let reason = if pkt.payload.len() > 1 {
                            cstr_from_fixed(&pkt.payload[1..])
                        } else {
                            String::from("Rejected")
                        };
                        self.last_status = reason;
                        self.state = QNetState::OFFLINE;
                    }
                }
                QNetPacketKind::RELIABLE => {
                    if let Some(sock) = &self.socket {
                        let _ = sock.send_ack(&pkt.peer, pkt.sequence);
                    }
                    if pkt.sequence > self.recv_reliable_seq {
                        self.recv_reliable_seq = pkt.sequence;
                        self.incoming_messages.push(pkt.payload);
                    }
                }
                QNetPacketKind::ACK => {
                    if pkt.sequence > self.last_acked_seq {
                        self.last_acked_seq = pkt.sequence;
                    }
                }
                QNetPacketKind::UNRELIABLE => {
                    self.incoming_messages.push(pkt.payload);
                }
            }
        }
    }
}
