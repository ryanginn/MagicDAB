//! Reed-Solomon RS(120,110) decoder for DAB+ superframes
//! (shortened RS(255,245), GF(2^8) with x^8+x^4+x^3+x^2+1, roots alpha^0..alpha^9).

const NROOTS: usize = 10;
const N: usize = 255;

pub struct ReedSolomon {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Default for ReedSolomon {
    fn default() -> Self {
        Self::new()
    }
}

impl ReedSolomon {
    pub fn new() -> Self {
        let mut exp = [0u8; 512];
        let mut log = [0u8; 256];
        let mut x: u16 = 1;
        for i in 0..255 {
            exp[i] = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11D;
            }
        }
        for i in 255..512 {
            exp[i] = exp[i - 255];
        }
        ReedSolomon { exp, log }
    }

    #[inline]
    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }

    #[inline]
    fn div(&self, a: u8, b: u8) -> u8 {
        if a == 0 {
            0
        } else {
            self.exp[(self.log[a as usize] as usize + 255 - self.log[b as usize] as usize) % 255]
        }
    }

    /// Correct a codeword in place (first byte = highest degree coefficient).
    /// Returns the number of corrected symbols or `None` if uncorrectable.
    pub fn decode(&self, cw: &mut [u8]) -> Option<usize> {
        let len = cw.len();
        debug_assert!(len > NROOTS && len <= N);
        // syndromes
        let mut synd = [0u8; NROOTS];
        let mut all_zero = true;
        for (j, s) in synd.iter_mut().enumerate() {
            let a = self.exp[j];
            let mut v = 0u8;
            for &c in cw.iter() {
                v = self.mul(v, a) ^ c;
            }
            *s = v;
            all_zero &= v == 0;
        }
        if all_zero {
            return Some(0);
        }
        // Berlekamp-Massey
        let mut lambda = [0u8; NROOTS + 1];
        let mut b = [0u8; NROOTS + 1];
        lambda[0] = 1;
        b[0] = 1;
        let mut l = 0usize;
        let mut m = 1usize;
        let mut bb = 1u8;
        for r in 0..NROOTS {
            let mut delta = synd[r];
            for i in 1..=l {
                delta ^= self.mul(lambda[i], synd[r - i]);
            }
            if delta == 0 {
                m += 1;
            } else if 2 * l <= r {
                let t = lambda;
                let coef = self.div(delta, bb);
                for i in m..=NROOTS {
                    lambda[i] ^= self.mul(coef, b[i - m]);
                }
                l = r + 1 - l;
                b = t;
                bb = delta;
                m = 1;
            } else {
                let coef = self.div(delta, bb);
                for i in m..=NROOTS {
                    lambda[i] ^= self.mul(coef, b[i - m]);
                }
                m += 1;
            }
        }
        if l == 0 || l > NROOTS / 2 {
            return None;
        }
        // Chien search over the positions of the (shortened) codeword
        let mut positions = Vec::with_capacity(l);
        for idx in 0..len {
            let degree = len - 1 - idx;
            // evaluate lambda at alpha^-degree
            let xinv = self.exp[(255 - degree % 255) % 255];
            let mut v = 0u8;
            let mut xp = 1u8;
            for &c in lambda.iter().take(l + 1) {
                v ^= self.mul(c, xp);
                xp = self.mul(xp, xinv);
            }
            if v == 0 {
                positions.push(idx);
            }
        }
        if positions.len() != l {
            return None;
        }
        // error evaluator omega = (S * lambda) mod x^NROOTS
        let mut omega = [0u8; NROOTS];
        for i in 0..NROOTS {
            let mut v = 0u8;
            for j in 0..=i.min(l) {
                v ^= self.mul(synd[i - j], lambda[j]);
            }
            omega[i] = v;
        }
        // Forney (fcr = 0): e = X * omega(X^-1) / lambda'(X^-1)
        for &idx in &positions {
            let degree = len - 1 - idx;
            let x = self.exp[degree % 255];
            let xinv = self.exp[(255 - degree % 255) % 255];
            let mut num = 0u8;
            let mut xp = 1u8;
            for &o in omega.iter() {
                num ^= self.mul(o, xp);
                xp = self.mul(xp, xinv);
            }
            // formal derivative: odd terms only
            let mut den = 0u8;
            let mut i = 1;
            while i <= l {
                let mut p = 1u8;
                for _ in 0..(i - 1) {
                    p = self.mul(p, xinv);
                }
                den ^= self.mul(lambda[i], p);
                i += 2;
            }
            if den == 0 {
                return None;
            }
            let e = self.mul(x, self.div(num, den));
            cw[idx] ^= e;
        }
        Some(positions.len())
    }

    /// Correct a codeword with the symbols at `erasures` (indices into `cw`)
    /// known to be unreliable: their values do not count, and e errors besides
    /// f erasures are corrected while 2e + f <= 10 (errors only: 5). Returns
    /// the number of symbols changed, or `None` if uncorrectable.
    pub fn decode_erasures(&self, cw: &mut [u8], erasures: &[usize]) -> Option<usize> {
        let len = cw.len();
        let f = erasures.len();
        if f > NROOTS || erasures.iter().any(|&e| e >= len) {
            return None;
        }
        if f == 0 {
            return self.decode(cw);
        }
        let mut synd = [0u8; NROOTS];
        for (j, s) in synd.iter_mut().enumerate() {
            let a = self.exp[j];
            let mut v = 0u8;
            for &c in cw.iter() {
                v = self.mul(v, a) ^ c;
            }
            *s = v;
        }
        // locator of the erasures: prod (1 - X x), X = alpha^degree
        let loc = |idx: usize| self.exp[(len - 1 - idx) % 255];
        let mut lambda = [0u8; NROOTS + 1];
        lambda[0] = 1;
        for (n, &e) in erasures.iter().enumerate() {
            let x = loc(e);
            for j in (1..=n + 1).rev() {
                lambda[j] ^= self.mul(x, lambda[j - 1]);
            }
        }
        // Berlekamp-Massey from the erasure locator on
        let mut b = lambda;
        let mut el = f;
        for r in f..NROOTS {
            let mut discr = 0u8;
            for i in 0..=r {
                if i <= NROOTS {
                    discr ^= self.mul(lambda[i], synd[r - i]);
                }
            }
            // b times x
            let shifted = {
                let mut t = [0u8; NROOTS + 1];
                t[1..].copy_from_slice(&b[..NROOTS]);
                t
            };
            if discr == 0 {
                b = shifted;
                continue;
            }
            let mut t = lambda;
            for i in 0..=NROOTS {
                t[i] ^= self.mul(discr, shifted[i]);
            }
            if 2 * el <= r + f {
                el = r + 1 + f - el;
                for i in 0..=NROOTS {
                    b[i] = self.div(lambda[i], discr);
                }
            } else {
                b = shifted;
            }
            lambda = t;
        }
        let deg = (0..=NROOTS).rev().find(|&i| lambda[i] != 0).unwrap_or(0);
        if deg == 0 || 2 * (deg - f.min(deg)) + f > NROOTS {
            return None;
        }
        // Chien search over the positions of the (shortened) codeword
        let mut positions = Vec::with_capacity(deg);
        for idx in 0..len {
            let degree = len - 1 - idx;
            let xinv = self.exp[(255 - degree % 255) % 255];
            let mut v = 0u8;
            let mut xp = 1u8;
            for &c in lambda.iter().take(deg + 1) {
                v ^= self.mul(c, xp);
                xp = self.mul(xp, xinv);
            }
            if v == 0 {
                positions.push(idx);
            }
        }
        if positions.len() != deg {
            return None;
        }
        let mut omega = [0u8; NROOTS];
        for i in 0..NROOTS {
            let mut v = 0u8;
            for j in 0..=i.min(deg) {
                v ^= self.mul(synd[i - j], lambda[j]);
            }
            omega[i] = v;
        }
        let mut changed = 0;
        for &idx in &positions {
            let degree = len - 1 - idx;
            let x = self.exp[degree % 255];
            let xinv = self.exp[(255 - degree % 255) % 255];
            let mut num = 0u8;
            let mut xp = 1u8;
            for &o in omega.iter() {
                num ^= self.mul(o, xp);
                xp = self.mul(xp, xinv);
            }
            let mut den = 0u8;
            let mut i = 1;
            while i <= deg {
                let mut p = 1u8;
                for _ in 0..(i - 1) {
                    p = self.mul(p, xinv);
                }
                den ^= self.mul(lambda[i], p);
                i += 2;
            }
            if den == 0 {
                return None;
            }
            let e = self.mul(x, self.div(num, den));
            if e != 0 {
                changed += 1;
            }
            cw[idx] ^= e;
        }
        Some(changed)
    }

    /// Systematic encoder (used by tests): `cw[..len-10]` data, parity written to the end.
    pub fn encode(&self, cw: &mut [u8]) {
        let len = cw.len();
        let k = len - NROOTS;
        // generator polynomial
        let mut gen = vec![1u8];
        for i in 0..NROOTS {
            let root = self.exp[i];
            let mut next = vec![0u8; gen.len() + 1];
            for (j, &g) in gen.iter().enumerate() {
                next[j] ^= g;
                next[j + 1] ^= self.mul(g, root);
            }
            gen = next;
        }
        let mut rem = vec![0u8; NROOTS];
        for i in 0..k {
            let fb = cw[i] ^ rem[0];
            rem.rotate_left(1);
            rem[NROOTS - 1] = 0;
            if fb != 0 {
                for j in 0..NROOTS {
                    rem[j] ^= self.mul(gen[j + 1], fb);
                }
            }
        }
        cw[k..].copy_from_slice(&rem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_up_to_five_errors() {
        let rs = ReedSolomon::new();
        let mut cw = [0u8; 120];
        for (i, b) in cw.iter_mut().enumerate().take(110) {
            *b = (i * 37 + 11) as u8;
        }
        rs.encode(&mut cw);
        let orig = cw;
        assert_eq!(rs.decode(&mut cw.clone()), Some(0));
        for errors in 1..=5 {
            let mut c = orig;
            for e in 0..errors {
                c[e * 23 + 3] ^= 0x5A + e as u8;
            }
            assert_eq!(rs.decode(&mut c), Some(errors));
            assert_eq!(c, orig);
        }
        let mut c = orig;
        for e in 0..7 {
            c[e * 13] ^= 0xFF;
        }
        let r = rs.decode(&mut c);
        assert!(r.is_none() || c != orig);
    }

    #[test]
    fn corrects_errors_and_erasures_up_to_ten_parity_symbols() {
        let rs = ReedSolomon::new();
        let mut seed = 5u32;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) as usize % n
        };
        for _ in 0..300 {
            let mut cw = [0u8; 120];
            for b in cw.iter_mut().take(110) {
                *b = rnd(256) as u8;
            }
            rs.encode(&mut cw);
            let orig = cw;
            let f = rnd(11);
            let e = rnd((10 - f) / 2 + 1);
            // distinct positions: the first f erased (some of them right after all), then e errors
            let mut pos: Vec<usize> = Vec::new();
            while pos.len() < f + e {
                let p = rnd(120);
                if !pos.contains(&p) {
                    pos.push(p);
                }
            }
            let mut c = orig;
            for (n, &p) in pos.iter().enumerate() {
                if n >= f || rnd(3) > 0 {
                    c[p] ^= 1 + rnd(255) as u8;
                }
            }
            assert!(rs.decode_erasures(&mut c, &pos[..f]).is_some(), "{e} errors, {f} erasures");
            assert_eq!(c, orig, "{e} errors, {f} erasures");
        }
    }
}
