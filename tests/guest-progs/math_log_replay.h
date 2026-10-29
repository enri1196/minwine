// Host-core ABI fingerprints, not accuracy goldens. D126.
// Regenerate with MINWINE_MATH_GENERATE_LOG_REPLAY=1 cargo test -p crt --features math-reference --test math_reference logarithm_exposure_fingerprints -- --exact
static const struct { uint64_t hash; unsigned count; } log_replay[] = {
    {UINT64_C(0x81c093894106cb6e), 373744}, // log Binary64 NearestEven
    {UINT64_C(0xb9200e57fc3683df), 373744}, // log Binary64 Down
    {UINT64_C(0xa74943f47c9f5d9d), 373744}, // log Binary64 Up
    {UINT64_C(0xd5a233513224a6b6), 373744}, // log Binary64 TowardZero
    {UINT64_C(0x52380296c85dca7d), 135286}, // log Binary32 NearestEven
    {UINT64_C(0xb36875cbcdbd1dc3), 135286}, // log Binary32 Down
    {UINT64_C(0x94797ad3635d4467), 135286}, // log Binary32 Up
    {UINT64_C(0xcc2aed0c80f7201f), 135286}, // log Binary32 TowardZero
    {UINT64_C(0x28a947f810a16f34), 373744}, // log2 Binary64 NearestEven
    {UINT64_C(0xe558e0760791ba97), 373744}, // log2 Binary64 Down
    {UINT64_C(0x5615d2ad4a33b1a1), 373744}, // log2 Binary64 Up
    {UINT64_C(0xcd026a23ec6ed2b3), 373744}, // log2 Binary64 TowardZero
    {UINT64_C(0x3bf0a5b02ea3fb4a), 135286}, // log2 Binary32 NearestEven
    {UINT64_C(0x00b0c7d64656608c), 135286}, // log2 Binary32 Down
    {UINT64_C(0xca2acf6b483b77a4), 135286}, // log2 Binary32 Up
    {UINT64_C(0xb2f8b950d26cad3b), 135286}, // log2 Binary32 TowardZero
    {UINT64_C(0x02fb50acee7b4055), 373744}, // log10 Binary64 NearestEven
    {UINT64_C(0xa76aeb76d7eaa827), 373744}, // log10 Binary64 Down
    {UINT64_C(0x4bfc7f5765ee4644), 373744}, // log10 Binary64 Up
    {UINT64_C(0xf765e62e9a926a7b), 373744}, // log10 Binary64 TowardZero
    {UINT64_C(0x6b23b3402425d077), 135286}, // log10 Binary32 NearestEven
    {UINT64_C(0xbc7e8d6f9a779a5b), 135286}, // log10 Binary32 Down
    {UINT64_C(0x81cc7e88c198ff53), 135286}, // log10 Binary32 Up
    {UINT64_C(0x3ad5840e570b28ef), 135286}, // log10 Binary32 TowardZero
    {UINT64_C(0xdb91c50b9156c745), 373744}, // log1p Binary64 NearestEven
    {UINT64_C(0x2b6cf6e0292c71e8), 373744}, // log1p Binary64 Down
    {UINT64_C(0x906498c04c5aae5f), 373744}, // log1p Binary64 Up
    {UINT64_C(0xcd6e03e6233bd683), 373744}, // log1p Binary64 TowardZero
    {UINT64_C(0xe3070110db2da025), 135286}, // log1p Binary32 NearestEven
    {UINT64_C(0x99a044a7ea7017d1), 135286}, // log1p Binary32 Down
    {UINT64_C(0x50a2a00d3feb36ed), 135286}, // log1p Binary32 Up
    {UINT64_C(0xd18aa9cc47cc26a1), 135286}, // log1p Binary32 TowardZero
};
