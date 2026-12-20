//! Python's `random.Random(seed).randrange(n)`.
//!
//! The generator was first written in Python, and the exams handed out then are identified by their
//! seed. Drawing the same number keeps them reproducible.

const N: usize = 624;
const M: usize = 397;

/// MT19937, seeded the way CPython seeds it from an integer.
struct MersenneTwister {
    state: [u32; N],
    index: usize,
}

impl MersenneTwister {
    fn from_seed(seed: u64) -> Self {
        let (low, high) = (seed as u32, (seed >> 32) as u32);
        let key: &[u32] = if high == 0 { &[low] } else { &[low, high] };

        let mut state = [0u32; N];
        state[0] = 19_650_218;
        for i in 1..N {
            let previous = state[i - 1] ^ (state[i - 1] >> 30);
            state[i] = previous.wrapping_mul(1_812_433_253).wrapping_add(i as u32);
        }
        let mut i = 1;
        for k in 0..N.max(key.len()) {
            let j = k % key.len();
            let previous = state[i - 1] ^ (state[i - 1] >> 30);
            state[i] = (state[i] ^ previous.wrapping_mul(1_664_525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i = advance(i, &mut state);
        }
        for _ in 1..N {
            let previous = state[i - 1] ^ (state[i - 1] >> 30);
            state[i] = (state[i] ^ previous.wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i = advance(i, &mut state);
        }
        state[0] = 0x8000_0000;
        Self { state, index: N }
    }

    fn next_u32(&mut self) -> u32 {
        if self.index == N {
            self.regenerate();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    fn regenerate(&mut self) {
        for i in 0..N {
            let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % N] & 0x7fff_ffff);
            let odd = if y & 1 == 1 { 0x9908_b0df } else { 0 };
            self.state[i] = self.state[(i + M) % N] ^ (y >> 1) ^ odd;
        }
        self.index = 0;
    }
}

fn advance(i: usize, state: &mut [u32; N]) -> usize {
    if i + 1 == N {
        state[0] = state[N - 1];
        1
    } else {
        i + 1
    }
}

/// The first `randrange(n)` a Python `Random(seed)` gives.
///
/// # Panics
///
/// If `n` is zero.
pub fn first_randrange(seed: u64, n: u32) -> u32 {
    assert!(n > 0, "can't draw from an empty range");
    let mut generator = MersenneTwister::from_seed(seed);
    let unused_bits = n.leading_zeros();
    loop {
        let candidate = generator.next_u32() >> unused_bits;
        if candidate < n {
            return candidate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cpython() {
        // Printed by: random.Random(seed).randrange(n)
        let cases = [
            (0, 1, 0),
            (0, 2, 1),
            (0, 7, 6),
            (0, 12, 6),
            (0, 64, 49),
            (0, 720, 394),
            (0, 46080, 25247),
            (0, 2147483653, 1654615998),
            (1, 1, 0),
            (1, 2, 0),
            (1, 7, 1),
            (1, 12, 2),
            (1, 64, 17),
            (1, 720, 137),
            (1, 46080, 8805),
            (1, 2147483653, 577090037),
            (69, 1, 0),
            (69, 2, 0),
            (69, 7, 5),
            (69, 12, 10),
            (69, 64, 4),
            (69, 720, 700),
            (69, 46080, 44842),
            (69, 2147483653, 160222076),
            (73, 1, 0),
            (73, 2, 1),
            (73, 7, 2),
            (73, 12, 4),
            (73, 64, 35),
            (73, 720, 286),
            (73, 46080, 18337),
            (73, 2147483653, 1201798311),
            (4294967296, 1, 0),
            (4294967296, 2, 0),
            (4294967296, 7, 0),
            (4294967296, 12, 1),
            (4294967296, 64, 14),
            (4294967296, 720, 115),
            (4294967296, 46080, 7405),
            (4294967296, 2147483653, 485306839),
            (1099511627783, 1, 0),
            (1099511627783, 2, 1),
            (1099511627783, 7, 4),
            (1099511627783, 12, 9),
            (1099511627783, 64, 60),
            (1099511627783, 720, 628),
            (1099511627783, 46080, 40219),
            (1099511627783, 2147483653, 2044078442),
        ];
        for (seed, n, expected) in cases {
            assert_eq!(first_randrange(seed, n), expected, "seed {seed}, n {n}");
        }
    }
}
