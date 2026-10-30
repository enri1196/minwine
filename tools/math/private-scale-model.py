#!/usr/bin/env python3
"""D156 independent exact Fraction oracle; consumes DUT observations, emits verdicts."""
from fractions import Fraction
import sys


def power(exponent):
    return Fraction(1 << exponent) if exponent >= 0 else Fraction(1, 1 << -exponent)


def logarithm2(value):
    exponent = value.numerator.bit_length() - value.denominator.bit_length()
    if value < power(exponent):
        exponent -= 1
    return exponent


def encode(value, fraction, bias, rounding, negative):
    sign = (1 << (fraction + (8 if fraction == 23 else 11))) if negative else 0
    infinity = ((2 * bias + 1) << fraction)
    exponent = logarithm2(value)
    if exponent > bias:
        to_infinity = rounding == 0 or (rounding == 1 and negative) or (rounding == 2 and not negative)
        return sign | (infinity if to_infinity else infinity - 1), 40, 3
    quantum = max(1 - bias - fraction, exponent - fraction)
    scaled = value / power(quantum)
    whole, remainder = divmod(scaled.numerator, scaled.denominator)
    if rounding == 0:
        twice = remainder * 2
        whole += twice > scaled.denominator or (twice == scaled.denominator and whole % 2 != 0)
    elif (rounding == 1 and negative) or (rounding == 2 and not negative):
        whole += remainder != 0
    if whole == 0:
        bits = 0
    elif whole < (1 << fraction):
        bits = whole
    else:
        top = whole.bit_length() - 1
        result_exponent = quantum + top
        bits = ((result_exponent + bias) << fraction) | (whole - (1 << top))
    inexact = remainder != 0
    tiny = bits < (1 << fraction)
    return sign | bits, (32 if inexact else 0) | (16 if inexact and tiny else 0), 4 if inexact and tiny else 0


def classify(bits, fraction, bias):
    magnitude = bits & ((1 << (fraction + (8 if fraction == 23 else 11))) - 1)
    infinity = (2 * bias + 1) << fraction
    return 2 if magnitude > infinity else 1 if magnitude == infinity else 0 if not magnitude else -2 if magnitude < (1 << fraction) else -1


def reference(kind, precision, rounding, bits, exponent, ftz, daz):
    fraction, bias = (23, 127) if precision == 32 else (52, 1023)
    sign_bit = 1 << (precision - 1)
    magnitude = bits & (sign_bit - 1)
    infinity = (2 * bias + 1) << fraction
    category = classify(bits, fraction, bias)
    if kind in ("unscale", "integer") and (not magnitude or magnitude >= infinity):
        return bits, 0, 0, category, 0
    if kind == "scale":
        if magnitude > infinity:
            quiet = 1 << (fraction - 1)
            return bits | quiet, int(not bits & quiet), 0, 2, 0
        if magnitude == infinity or not magnitude:
            return bits, 0, 0, category, 0
        if daz and magnitude < (1 << fraction):
            return bits & sign_bit, 0, 0, 0, 0
    field = magnitude >> fraction
    mantissa = (magnitude & ((1 << fraction) - 1)) | ((1 << fraction) if field else 0)
    input_exponent = (field if field else 1) - bias - fraction
    if kind == "integer":
        if exponent <= input_exponent:
            return bits, 0, 0, category, 0
        if exponent > mantissa.bit_length() - 1 + input_exponent:
            return bits & sign_bit, 0, 0, 0, 0
        value = Fraction(mantissa) * power(input_exponent)
        unit = power(exponent)
        scaled = value / unit
        truncated = (scaled.numerator // scaled.denominator) * unit
        result, flags, error = encode(truncated, fraction, bias, 0, bool(bits & sign_bit))
        return result, flags, error, classify(result, fraction, bias), 0
    if kind == "unscale":
        value = Fraction(mantissa) * power(input_exponent)
        result_exponent = logarithm2(value) + 1
        result, flags, error = encode(value / power(result_exponent), fraction, bias, 0, bool(bits & sign_bit))
        return result, flags, error, classify(result, fraction, bias), result_exponent
    total_exponent = input_exponent + exponent
    # Bound enormous signed32 exponents before allocating a huge rational.
    top = mantissa.bit_length() - 1 + total_exponent
    if top > bias:
        value = power(bias + 1)
    elif top < 1 - bias - fraction - 2:
        value = power(1 - bias - fraction - 3)
    else:
        value = Fraction(mantissa) * power(total_exponent)
    result, flags, error = encode(value, fraction, bias, rounding, bool(bits & sign_bit))
    if ftz and 0 < (result & (sign_bit - 1)) < (1 << fraction):
        result &= sign_bit
        flags |= 48
        error = 4
    return result, flags, error, classify(result, fraction, bias), 0


def main():
    failures = 0
    count = 0
    for line in sys.stdin:
        fields = line.split()
        kind = fields[0]
        precision, rounding = map(int, fields[1:3])
        bits = int(fields[3], 16)
        exponent, ftz, daz = map(int, fields[4:7])
        got = (int(fields[7], 16), *map(int, fields[8:12]))
        expected = reference(kind, precision, rounding, bits, exponent, ftz, daz)
        if got != expected:
            failures += 1
            if failures <= 16:
                print(f"FAIL input={line.strip()} expected={expected}", flush=True)
        count += 1
    print(f"SUMMARY count={count} failures={failures} exact_fraction_model=1", flush=True)
    return int(failures != 0 or count == 0)


if __name__ == "__main__":
    raise SystemExit(main())
