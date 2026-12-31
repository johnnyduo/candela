# Julia bindings for TCS-1 via zero-overhead `ccall` into `libtokcandle_ffi`.
module TokCandle

function _find_lib()::String
    if haskey(ENV, "TOKCANDLE_LIB") && isfile(ENV["TOKCANDLE_LIB"])
        return ENV["TOKCANDLE_LIB"]
    end
    root = normpath(joinpath(@__DIR__, "..", "..", "target", "release"))
    for name in ("libtokcandle_ffi.dylib", "libtokcandle_ffi.so", "tokcandle_ffi.dll")
        p = joinpath(root, name)
        isfile(p) && return p
    end
    return "libtokcandle_ffi"
end

const LIB_PATH = _find_lib()

function version_code()::UInt32
    ccall((:tcs_version_code, LIB_PATH), UInt32, ())
end

"""Encode a flat `6*n` Vector{Float64} (interleaved OHLCVA) into `(tokens, anchor)`."""
function encode(ohlcva::Vector{Float64}; anchor_sigma::Float64=0.01, dt_ref::Float64=60.0)
    @assert length(ohlcva) % 6 == 0 "Input length must be a multiple of 6"
    n = div(length(ohlcva), 6)
    sigma = (isfinite(anchor_sigma) && anchor_sigma > 0.0) ? anchor_sigma : 0.01
    if n == 0
        return UInt64[], Float64[1.0, sigma, 1.0]
    end
    tokens = Vector{UInt64}(undef, n)
    anchor = Vector{Float64}(undef, 3)
    rc = ccall((:tcs_encode_ohlcv, LIB_PATH), Int32,
        (Ptr{Float64}, Csize_t, Float64, Float64, Ptr{UInt64}, Ptr{Float64}),
        ohlcva, n, sigma, dt_ref, tokens, anchor)
    rc == n || error("tcs_encode_ohlcv failed: $rc")
    return tokens, anchor
end

"""Decode `n` KToken64 integers at tier `0=T0, 1=T1, 2=T2` into `6*n` OHLCVA Float64."""
function decode(tokens::Vector{UInt64}, anchor::Vector{Float64}; tier::Integer=2, dt_ref::Float64=60.0)
    @assert length(anchor) >= 3 "Anchor must contain [close, sigma, volume]"
    @assert 0 <= tier <= 2 "Tier must be 0, 1, or 2"
    n = length(tokens)
    if n == 0
        return Float64[]
    end
    out = Vector{Float64}(undef, n * 6)
    rc = ccall((:tcs_decode_ohlcv, LIB_PATH), Int32,
        (Ptr{UInt64}, Csize_t, Float64, Float64, Float64, Float64, UInt8, Ptr{Float64}),
        tokens, n, anchor[1], anchor[2], anchor[3], dt_ref, UInt8(tier), out)
    rc == n || error("tcs_decode_ohlcv failed: $rc")
    return out
end

end # module
