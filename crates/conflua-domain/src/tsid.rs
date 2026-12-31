use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Crockford's Base32 alphabet used by `tsidpy` / `tsid-creator`.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// TSID custom epoch: 2020-01-01T00:00:00Z in Unix milliseconds.
const TSID_EPOCH_MS: u64 = 1_577_836_800_000;
const NODE_BITS: u32 = 10;
const COUNTER_BITS: u32 = 12;
const MAX_NODE: u16 = (1 << NODE_BITS) - 1; // 1023
const RANDOM_MASK: u64 = (1 << (NODE_BITS + COUNTER_BITS)) - 1; // 22 bits
const COUNTER_MASK: u64 = (1 << COUNTER_BITS) - 1; // 12 bits

/// Check whether `value` is a canonical 13-character Crockford Base32 TSID.
pub fn is_tsid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 13 {
        return false;
    }
    if !(b'0'..=b'7').contains(&bytes[0]) {
        return false;
    }
    bytes[1..].iter().all(|b| ALPHABET.contains(b))
}

/// Validate and return a canonical 13-character TSID.
pub fn require_tsid(value: &str) -> Result<&str, &'static str> {
    if is_tsid(value) {
        Ok(value)
    } else {
        Err("Expected a canonical 13-character TSID")
    }
}

/// Encode a 64-bit TSID integer into a 13-character Crockford Base32 string.
pub fn encode_tsid(raw: u64) -> String {
    let mut out = [0u8; 13];
    for (i, slot) in out.iter_mut().enumerate() {
        let shift = (12 - i) * 5;
        let idx = ((raw >> shift) & 0x1F) as usize;
        *slot = ALPHABET[idx];
    }
    // SAFETY: ALPHABET contains only ASCII bytes.
    unsafe { String::from_utf8_unchecked(out.to_vec()) }
}

/// Decode a canonical 13-character Crockford Base32 TSID into its 64-bit value.
pub fn decode_tsid(value: &str) -> Result<u64, &'static str> {
    require_tsid(value)?;
    let mut acc = 0u64;
    for b in value.bytes() {
        let digit = ALPHABET
            .iter()
            .position(|&c| c == b)
            .ok_or("Invalid TSID character")? as u64;
        acc = (acc << 5) | digit;
    }
    Ok(acc)
}

fn current_epoch_ms() -> u64 {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(TSID_EPOCH_MS);
    now_ms.saturating_sub(TSID_EPOCH_MS)
}

fn random_counter_seed() -> u64 {
    let mut buf = [0u8; 2];
    let _ = getrandom::getrandom(&mut buf);
    (u16::from_be_bytes(buf) as u64) & COUNTER_MASK
}

struct GeneratorState {
    node: u16,
    last_ms: u64,
    counter: u64,
}

/// Thread-safe TSID generator compatible with `tsidpy` (node_bits = 10, 0..=1023).
pub struct TsidSource {
    state: Mutex<GeneratorState>,
}

impl TsidSource {
    pub fn new(node: u16) -> Result<Self, &'static str> {
        if node > MAX_NODE {
            return Err("TSID node must be between 0 and 1023");
        }
        Ok(Self {
            state: Mutex::new(GeneratorState {
                node,
                last_ms: 0,
                counter: 0,
            }),
        })
    }

    pub fn node(&self) -> u16 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).node
    }

    pub fn configure(&self, node: u16) -> Result<(), &'static str> {
        if node > MAX_NODE {
            return Err("TSID node must be between 0 and 1023");
        }
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.node = node;
        Ok(())
    }

    pub fn next(&self) -> String {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = current_epoch_ms();
        let (ts_ms, counter) = if now_ms > guard.last_ms {
            let seed = random_counter_seed();
            guard.last_ms = now_ms;
            guard.counter = seed;
            (now_ms, seed)
        } else {
            let next_counter = (guard.counter + 1) & COUNTER_MASK;
            if next_counter == 0 {
                // Counter overflow within the same millisecond: advance logical clock by 1ms.
                guard.last_ms = guard.last_ms.saturating_add(1);
                guard.counter = 0;
                (guard.last_ms, 0)
            } else {
                guard.counter = next_counter;
                (guard.last_ms, next_counter)
            }
        };

        let node_part = (guard.node as u64) << COUNTER_BITS;
        let random_part = (node_part | counter) & RANDOM_MASK;
        let raw = (ts_ms << (NODE_BITS + COUNTER_BITS)) | random_part;
        encode_tsid(raw)
    }
}

fn default_source() -> &'static TsidSource {
    static SOURCE: OnceLock<TsidSource> = OnceLock::new();
    SOURCE.get_or_init(|| TsidSource::new(0).expect("node 0 is valid"))
}

pub fn new_tsid() -> String {
    default_source().next()
}

pub fn configure_tsid_node(node: u16) -> Result<(), &'static str> {
    default_source().configure(node)
}

pub fn current_tsid_node() -> u16 {
    default_source().node()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn generates_canonical_sortable_unique_tsids() {
        let src = TsidSource::new(42).unwrap();
        let mut seen = HashSet::new();
        let mut prev = String::new();
        for _ in 0..500 {
            let id = src.next();
            assert_eq!(id.len(), 13);
            assert!(is_tsid(&id), "invalid TSID: {id}");
            assert!(seen.insert(id.clone()), "duplicate TSID: {id}");
            if !prev.is_empty() {
                assert!(id > prev, "expected monotonic order: {id} > {prev}");
            }
            let decoded = decode_tsid(&id).unwrap();
            let node = ((decoded >> COUNTER_BITS) & (MAX_NODE as u64)) as u16;
            assert_eq!(node, 42);
            prev = id;
        }
    }

    #[test]
    fn validates_tsid_and_node_bounds() {
        assert!(TsidSource::new(1023).is_ok());
        assert!(TsidSource::new(1024).is_err());
        assert!(is_tsid("0SNR3A7P40EW8"));
        assert!(!is_tsid(""));
        assert!(!is_tsid("8SNR3A7P40EW8")); // leading char > 7
        assert!(!is_tsid("0SNR3A7P40EIL")); // forbidden I/L
        assert!(!is_tsid("0snr3a7p40ew8")); // lowercase
        assert!(!is_tsid("0SNR3A7P40EW")); // length 12
    }
}
