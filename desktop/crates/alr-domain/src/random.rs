//! PHP's random draw (`Random\Randomizer(new Random\Engine\Mt19937($seed))`), so that the same seed
//! draws the same studies here and in the web version (section 3.6 of the plan).
//!
//! Port of PHP 8.2+'s `ext/random`: the standard Mersenne Twister (`MT_RAND_MT19937` mode, full
//! 32-bit output), the unbiased range reduction (`php_random_range`), and the shuffle of
//! `shuffleArray` (Fisher-Yates from back to front).

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER: u32 = 0x8000_0000;
const LOWER: u32 = 0x7fff_ffff;
/// `PHP_RANDOM_RANGE_ATTEMPTS`: after that PHP gives up with an error (in practice, never).
const RANGE_ATTEMPTS: u32 = 50;

/// `Random\Engine\Mt19937` in the default mode.
#[derive(Clone)]
pub struct Mt19937 {
    state: [u32; N],
    index: usize,
}

impl Mt19937 {
    pub fn new(seed: u32) -> Self {
        let mut state = [0u32; N];
        state[0] = seed;
        for i in 1..N {
            let prev = state[i - 1];
            state[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        let mut mt = Self { state, index: N };
        mt.reload();
        mt
    }

    fn reload(&mut self) {
        let twist = |m: u32, u: u32, v: u32| {
            let y = (u & UPPER) | (v & LOWER);
            m ^ (y >> 1) ^ (0u32.wrapping_sub(v & 1) & MATRIX_A)
        };
        for i in 0..N - M {
            self.state[i] = twist(self.state[i + M], self.state[i], self.state[i + 1]);
        }
        for i in N - M..N - 1 {
            self.state[i] = twist(self.state[i + M - N], self.state[i], self.state[i + 1]);
        }
        self.state[N - 1] = twist(self.state[M - 1], self.state[N - 1], self.state[0]);
        self.index = 0;
    }

    /// `generate()`: the next 32-bit number.
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.reload();
        }
        let mut s = self.state[self.index];
        self.index += 1;
        s ^= s >> 11;
        s ^= (s << 7) & 0x9d2c_5680;
        s ^= (s << 15) & 0xefc6_0000;
        s ^ (s >> 18)
    }
}

/// `Random\Randomizer` over an [`Mt19937`].
#[derive(Clone)]
pub struct Randomizer {
    engine: Mt19937,
}

impl Randomizer {
    pub fn new(seed: u32) -> Self {
        Self {
            engine: Mt19937::new(seed),
        }
    }

    /// `rand_range32`: a number in `0..=umax` without modulo bias.
    fn range32(&mut self, umax: u32) -> u32 {
        let mut result = self.engine.next_u32();
        if umax == u32::MAX {
            return result;
        }
        let umax = umax + 1;
        if umax & (umax - 1) == 0 {
            return result & (umax - 1);
        }
        let limit = u32::MAX - (u32::MAX % umax) - 1;
        let mut count = 0;
        while result > limit && count < RANGE_ATTEMPTS {
            count += 1;
            result = self.engine.next_u32();
        }
        result % umax
    }

    /// `rand_range64`: two 32-bit numbers make one of 64.
    fn range64(&mut self, umax: u64) -> u64 {
        let draw = |e: &mut Mt19937| {
            let low = u64::from(e.next_u32());
            low | (u64::from(e.next_u32()) << 32)
        };
        let mut result = draw(&mut self.engine);
        if umax == u64::MAX {
            return result;
        }
        let umax = umax + 1;
        if umax & (umax - 1) == 0 {
            return result & (umax - 1);
        }
        let limit = u64::MAX - (u64::MAX % umax) - 1;
        let mut count = 0;
        while result > limit && count < RANGE_ATTEMPTS {
            count += 1;
            result = draw(&mut self.engine);
        }
        result % umax
    }

    /// `getInt($min, $max)`, with both ends included.
    pub fn get_int(&mut self, min: i64, max: i64) -> i64 {
        let umax = (max as u64).wrapping_sub(min as u64);
        if umax > u64::from(u32::MAX) {
            (self.range64(umax) as i64).wrapping_add(min)
        } else {
            i64::from(self.range32(umax as u32)).wrapping_add(min)
        }
    }

    /// `shuffleArray`: shuffles in place, like `php_array_data_shuffle`.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        let mut left = items.len();
        if left == 0 {
            return;
        }
        loop {
            left -= 1;
            if left == 0 {
                break;
            }
            let j = self.get_int(0, left as i64) as usize;
            if j != left {
                items.swap(left, j);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_mt19937_outputs() {
        // Reference values of std::mt19937 (C++11, default seed 5489).
        let mut mt = Mt19937::new(5489);
        assert_eq!(mt.next_u32(), 3_499_211_612);
        for _ in 1..9_999 {
            mt.next_u32();
        }
        assert_eq!(mt.next_u32(), 4_123_659_995);
        // Seed of the original paper by Matsumoto and Nishimura (init_genrand(5489) too).
        let mut mt = Mt19937::new(1);
        assert_eq!(mt.next_u32(), 1_791_095_845);
    }

    #[test]
    fn ranges_stay_inside_and_powers_of_two_mask() {
        let mut r = Randomizer::new(42);
        for _ in 0..1_000 {
            let v = r.get_int(0, 6);
            assert!((0..=6).contains(&v));
        }
        // Range whose size is a power of two: only the mask of the low bits.
        let mut a = Randomizer::new(7);
        let mut b = Mt19937::new(7);
        assert_eq!(a.get_int(0, 15), i64::from(b.next_u32() & 15));
        // A single possible value still consumes a number, as in PHP.
        let mut c = Randomizer::new(7);
        assert_eq!(c.get_int(0, 0), 0);
        assert_eq!(c.get_int(0, 15), i64::from(b.next_u32() & 15));
    }

    #[test]
    fn shuffle_is_a_seeded_permutation() {
        let mut items: Vec<i64> = (1..=50).collect();
        Randomizer::new(123).shuffle(&mut items);
        let mut again: Vec<i64> = (1..=50).collect();
        Randomizer::new(123).shuffle(&mut again);
        assert_eq!(items, again);
        assert_ne!(items, (1..=50).collect::<Vec<_>>());
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (1..=50).collect::<Vec<_>>());
        let mut one = vec![9];
        Randomizer::new(1).shuffle(&mut one);
        assert_eq!(one, vec![9]);
    }
}
