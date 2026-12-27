#!/usr/bin/env python3
"""Generate tests/reference/mod.rs: reference values for hypatia-stats.

Run from the crate directory:   python3 -I tests/gen_reference.py
Needs mpmath (written against 1.4.1). Every value is computed with 100-digit
arithmetic from the exact binary value of each double argument and then
rounded once to the nearest f64.  The Stirling-error table in
src/special.rs was produced with `python3 -I tests/gen_reference.py --stirling`.
"""
import math
import os
import random
import sys

from mpmath import mp, mpf

mp.dps = 100
rnd = random.Random(20260101)


def lit(x):
    return repr(float(x))


# ---------------------------------------------------------------- generic sums

def cdf_walk(pmf, up, down, lo, hi, mode, k):
    """P(X <= k) by exact-ish summation at 100 digits, away from the mode."""
    if k < lo:
        return mpf(0)
    if k >= hi:
        return mpf(1)

    def run(start, last, ratio, step):
        t = pmf(start)
        s = mpf(0)
        i = start
        while True:
            s += t
            if i == last or t == 0:
                break
            r = ratio(i)
            if r < 1 and t * r < s * mpf(10) ** -60 * (1 - r):
                break
            t *= r
            i += step
        return s

    if k < mode:
        return run(k, lo, down, -1)
    return 1 - run(k + 1, hi, up, 1)


def quantile(cdf, q, lo, hi):
    """Smallest k in [lo, hi] with cdf(k) >= q, or None when q is too close to a step."""
    a, b = lo, hi
    while a < b:
        m = (a + b) // 2
        if cdf(m) >= q:
            b = m
        else:
            a = m + 1
    k = a
    q = mpf(q)
    if abs(cdf(k) - q) < q * mpf(10) ** -11:
        return None
    if k > lo and abs(cdf(k - 1) - q) < q * mpf(10) ** -11:
        return None
    return k


# ------------------------------------------------------------------- binomial

def binom_funcs(n, p):
    p = mpf(p)
    q = 1 - p
    lg = mp.loggamma

    def pmf(k):
        if k < 0 or k > n:
            return mpf(0)
        return mp.exp(lg(n + 1) - lg(k + 1) - lg(n - k + 1) + k * mp.log(p) + (n - k) * mp.log(q))

    up = lambda i: (n - i) * p / ((i + 1) * q)
    down = lambda i: i * q / ((n - i + 1) * p)
    mode = int(math.floor((n + 1) * float(p)))
    mode = min(mode, n)
    cdf = lambda k: cdf_walk(pmf, up, down, 0, n, mode, k)
    return pmf, cdf


def binom_cases():
    usual = []
    for n in (5, 8, 10, 15, 20, 30, 50, 80, 100, 200, 350, 500):
        for p in (0.001, 0.01, 0.05, 0.1, 0.25, 0.3, 0.5, 0.7, 0.9, 0.99, 0.999):
            usual.append((n, p))
    rnd.shuffle(usual)
    params = usual[:36]
    extreme = [(10000, 0.37), (10000, 0.5), (10000, 0.001), (10000, 0.999), (1000000, 0.5),
               (1000000, 0.001), (1000000, 0.3), (1000000, 0.999), (100000, 0.02)]
    return params, extreme


def pick_ks(n, p, count):
    mean = n * p
    sd = math.sqrt(n * p * (1 - p)) or 1.0
    ks = {0, n, int(mean)}
    for z in (-6, -3, -2, -1, -0.5, 0.5, 1, 2, 3, 6, 10, 20):
        ks.add(min(n, max(0, int(round(mean + z * sd)))))
    ks = sorted(ks)
    rnd.shuffle(ks)
    return ks[:count]


def gen_binomial():
    d, c, qrows = [], [], []
    params, extreme = binom_cases()
    for n, p in params + extreme:
        pmf, cdf = binom_funcs(n, p)
        big = n >= 10000
        for k in pick_ks(n, p, 3 if not big else 4):
            v = pmf(k)
            if v > mpf(10) ** -290:
                d.append((k, n, p, v))
            v = cdf(k)
            if v > mpf(10) ** -290:
                c.append((k, n, p, v))
        qs = [1e-10, 0.001, 0.025, 0.1, 0.25, 0.5, 0.75, 0.9, 0.975, 0.999, 1 - 1e-9]
        rnd.shuffle(qs)
        for q in qs[: (2 if not big else 3)]:
            k = quantile(cdf, q, 0, n)
            if k is not None:
                qrows.append((q, n, p, k))
    # sanity: cdf against brute-force sum for a few small cases
    pmf, cdf = binom_funcs(60, 0.3)
    for k in (3, 18, 40):
        assert abs(cdf(k) - sum(pmf(i) for i in range(k + 1))) < mpf(10) ** -80
    return d, c, qrows


# ------------------------------------------------------------------- Poisson

def pois_funcs(lam):
    lam = mpf(lam)

    def pmf(k):
        return mp.exp(-lam + k * mp.log(lam) - mp.loggamma(k + 1))

    up = lambda i: lam / (i + 1)
    down = lambda i: i / lam
    cdf = lambda k: cdf_walk(pmf, up, down, 0, math.inf, int(lam), k)
    return pmf, cdf


def gen_poisson():
    d, c, qrows = [], [], []
    lams = [0.001, 0.01, 0.1, 0.5, 1, 2.5, 4, 7.3, 10, 15, 25, 40, 75, 120, 300, 500, 1000, 5000,
            20000, 100000, 1000000]
    for lam in lams:
        pmf, cdf = pois_funcs(lam)
        sd = math.sqrt(lam)
        ks = {0, int(lam), int(lam) + 1}
        for z in (-6, -3, -2, -1, 1, 2, 3, 6, 12, 25):
            ks.add(max(0, int(round(lam + z * sd))))
        ks = sorted(ks)
        rnd.shuffle(ks)
        for k in ks[:4]:
            v = pmf(k)
            if v > mpf(10) ** -290:
                d.append((k, lam, v))
            v = cdf(k)
            if v > mpf(10) ** -290:
                c.append((k, lam, v))
        qs = [1e-10, 0.001, 0.025, 0.1, 0.25, 0.5, 0.75, 0.9, 0.975, 0.999, 1 - 1e-9]
        rnd.shuffle(qs)
        for q in qs[:2]:
            k = quantile(cdf, q, 0, int(lam + 40 * sd + 100))
            if k is not None:
                qrows.append((q, lam, k))
    return d, c, qrows


# -------------------------------------------------------------- hypergeometric

def hyper_funcs(a, b, n):
    N = a + b
    lo, hi = max(0, n - b), min(n, a)
    den = math.comb(N, n)

    def pmf(k):
        if k < lo or k > hi:
            return mpf(0)
        return mpf(math.comb(a, k) * math.comb(b, n - k)) / den

    up = lambda i: mpf((a - i) * (n - i)) / ((i + 1) * (b - n + i + 1))
    down = lambda i: mpf(i * (b - n + i)) / ((a - i + 1) * (n - i + 1))
    mode = min(max((n + 1) * (a + 1) // (N + 2), lo), hi)
    cdf = lambda k: cdf_walk(pmf, up, down, lo, hi, mode, k)
    return pmf, cdf, lo, hi


def gen_hyper():
    d, c, qrows = [], [], []
    params = [(5, 7, 4), (10, 10, 5), (3, 20, 8), (20, 3, 8), (12, 30, 10), (25, 25, 20),
              (50, 150, 30), (100, 100, 60), (7, 500, 40), (300, 200, 100), (40, 960, 120),
              (999, 1, 500), (1, 999, 500), (250, 750, 400), (2000, 8000, 1500),
              (30000, 70000, 5000), (300000, 700000, 1000), (500000, 500000, 2000),
              (10, 999990, 5000), (999000, 1000, 3000), (250000, 750000, 3000), (7, 8, 15),
              (4, 4, 0), (0, 9, 5), (9, 0, 5), (60, 40, 100)]
    for a, b, n in params:
        pmf, cdf, lo, hi = hyper_funcs(a, b, n)
        N = a + b
        mean = n * a / N
        sd = math.sqrt(max(n * (a / N) * (b / N) * (N - n) / max(N - 1, 1), 1e-9))
        ks = {lo, hi, int(mean)}
        for z in (-8, -4, -2, -1, 1, 2, 4, 8):
            ks.add(min(hi, max(lo, int(round(mean + z * sd)))))
        ks = sorted(ks)
        rnd.shuffle(ks)
        for k in ks[:4]:
            v = pmf(k)
            if v > mpf(10) ** -290:
                d.append((k, a, b, n, v))
            v = cdf(k)
            if v > mpf(10) ** -290:
                c.append((k, a, b, n, v))
        if hi > lo:
            qs = [1e-10, 0.001, 0.025, 0.1, 0.25, 0.5, 0.75, 0.9, 0.975, 0.999, 1 - 1e-9]
            rnd.shuffle(qs)
            for q in qs[:2]:
                k = quantile(cdf, q, lo, hi)
                if k is not None:
                    qrows.append((q, a, b, n, k))
    return d, c, qrows


# ---------------------------------------------------------------------- normal

def gen_normal():
    mp.dps = 150
    d, c, qrows = [], [], []
    mus = [0.0, 1.5, -3.0, 100.0, 0.2, 1e4]
    sigmas = [1.0, 0.1, 2.5, 15.0, 1e-3, 1.0, 1.0, 7.0]
    zs = [0.0, 0.1, -0.3, 0.75, -1.0, 1.5, -2.0, 2.5, -3.5, 5.0, -6.0, 8.0, -10.0, -12.5, 20.0,
          -20.0, -25.0, -30.0, -37.0, 37.0, 1e-5, -1e-9]
    for z in zs:
        for _ in range(2):
            mu = rnd.choice(mus)
            sg = rnd.choice(sigmas)
            x = mu + z * sg
            zz = (mpf(x) - mpf(mu)) / mpf(sg)
            v = mp.exp(-zz * zz / 2) / (sg * mp.sqrt(2 * mp.pi))
            if v > mpf(10) ** -300:
                d.append((x, mu, sg, v))
            v = mp.erfc(-zz / mp.sqrt(2)) / 2
            if v > mpf(10) ** -300:
                c.append((x, mu, sg, v))
    for x in (-30.0, -38.0, -8.0, 8.0, -1.0, 1.0, 0.0, -5.5, 0.5):
        zz = mpf(x)
        c.append((x, 0.0, 1.0, mp.erfc(-zz / mp.sqrt(2)) / 2))
    qs = [0.2, 0.025, 0.5, 0.3, 0.7, 0.9, 0.975, 0.999, 1e-3, 1e-5, 1e-10, 1e-20, 1e-100, 1e-300,
          0.4999999, 0.5000001, 0.5 - 1e-10, 0.6, 0.15, 0.0001, 1 - 1e-12, 0.31, 0.69, 0.05,
          0.95, 0.001, 0.999999]
    for q in qs:
        for mu, sg in ((0.0, 1.0), (rnd.choice(mus), rnd.choice(sigmas))):
            mp.dps = 200 + int(-math.log10(min(q, 1 - q) if q < 1 else 1e-20))
            e = mp.erfinv(2 * mpf(q) - 1) * mp.sqrt(2)
            assert abs(mp.erfc(-e / mp.sqrt(2)) / 2 - q) < q * mpf(10) ** -100
            qrows.append((q, mu, sg, mpf(mu) + mpf(sg) * e))
    mp.dps = 100
    return d, c, qrows


# --------------------------------------------------------------- combinatorics

def gen_comb():
    fact = [(n, mp.factorial(n)) for n in list(range(0, 31)) + [40, 50, 69, 100, 121, 150, 169, 170]]
    for _ in range(10):
        n = rnd.randint(31, 170)
        fact.append((n, mp.factorial(n)))
    comb, perm = [], []
    pairs = [(0, 0), (1, 0), (1, 1), (5, 2), (10, 5), (20, 10), (30, 15), (52, 5), (52, 13),
             (60, 30), (100, 50), (100, 3), (1000, 2), (1000, 3), (1000, 500), (1029, 514),
             (10 ** 6, 2), (10 ** 6, 3), (10 ** 6, 5), (10 ** 9, 2), (10 ** 9, 3), (4000000, 1),
             (50, 25), (66, 33), (67, 33), (68, 34), (90, 45), (200, 100), (300, 150), (500, 250)]
    for _ in range(14):
        n = rnd.randint(2, 900)
        pairs.append((n, rnd.randint(0, n)))
    for n, k in pairs:
        v = math.comb(n, k)
        if v < 10 ** 300:
            comb.append((n, k, v))
    pp = [(0, 0), (5, 5), (5, 2), (10, 3), (20, 20), (25, 10), (52, 5), (170, 170), (100, 60),
          (1000, 50), (10 ** 6, 3), (10 ** 6, 20), (10 ** 9, 4), (22, 22), (23, 20), (18, 18),
          (19, 19), (13, 13), (12, 12), (40, 30), (60, 55), (150, 100), (300, 60), (100, 10)]
    for _ in range(12):
        n = rnd.randint(2, 400)
        pp.append((n, rnd.randint(0, n)))
    for n, k in pp:
        v = math.perm(n, k)
        if v < 10 ** 300:
            perm.append((n, k, v))
    return fact, comb, perm


# ---------------------------------------------------------------------- output

def rows(name, ty, data):
    out = [f"pub const {name}: &[{ty}] = &["]
    for r in data:
        out.append("    (" + ", ".join(lit(x) for x in r) + "),")
    out.append("];\n")
    return "\n".join(out)


def main():
    if "--stirling" in sys.argv:
        print("const STIRLERR_TABLE: [f64; 21] = [")
        for n in range(21):
            if n == 0:
                print("    0.0,")
                continue
            v = mp.loggamma(n + 1) - (n + mpf(1) / 2) * mp.log(n) + n - mp.log(2 * mp.pi) / 2
            print("    " + lit(v) + ",")
        print("];")
        return
    out = ["// @generated by tests/gen_reference.py (mpmath, 100 digits). Do not edit.",
           "#![allow(clippy::approx_constant, clippy::excessive_precision)]\n"]
    t4, t3, t2 = "(f64, f64, f64, f64)", "(f64, f64, f64)", "(f64, f64)"
    t5 = "(f64, f64, f64, f64, f64)"
    d, c, q = gen_binomial()
    out += [rows("DBINOM", t4, d), rows("PBINOM", t4, c), rows("QBINOM", t4, q)]
    d, c, q = gen_hyper()
    out += [rows("DHYPERGEOM", t5, d), rows("PHYPERGEOM", t5, c), rows("QHYPERGEOM", t5, q)]
    d, c, q = gen_poisson()
    out += [rows("DPOIS", t3, d), rows("PPOIS", t3, c), rows("QPOIS", t3, q)]
    d, c, q = gen_normal()
    out += [rows("DNORM", t4, d), rows("PNORM", t4, c), rows("QNORM", t4, q)]
    f, cb, pm = gen_comb()
    out += [rows("FACTORIAL", t2, f), rows("COMBIN", t3, cb), rows("PERMUT", t3, pm)]
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "reference", "mod.rs")
    with open(path, "w") as fh:
        fh.write("\n".join(out))
    print("wrote", path)


main()
