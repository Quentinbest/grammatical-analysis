const IPV4_LOOPBACK_RE =
  /^127\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)$/;
const IPV6_MAPPED_LOOPBACK_HEX_RE = /^::ffff:7f[0-9a-f]{2}:[0-9a-f]{1,4}$/;
const IPV6_MAPPED_LOOPBACK_DOTTED_RE =
  /^::ffff:127\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)$/;

function isLoopbackHost(hostname: string): boolean {
  const unbracketed = hostname.trim().toLowerCase().replace(/^\[|\]$/g, "");
  const normalized = unbracketed.endsWith(".") ? unbracketed.slice(0, -1) : unbracketed;
  if (!normalized || normalized.startsWith(".") || normalized.endsWith(".")) {
    return false;
  }
  if (normalized === "localhost" || normalized === "::1") {
    return true;
  }
  if (normalized.endsWith(".localhost")) {
    const prefix = normalized.slice(0, -".localhost".length);
    return prefix.length > 0 && !prefix.startsWith(".") && !prefix.endsWith(".");
  }
  return (
    IPV4_LOOPBACK_RE.test(normalized) ||
    IPV6_MAPPED_LOOPBACK_HEX_RE.test(normalized) ||
    IPV6_MAPPED_LOOPBACK_DOTTED_RE.test(normalized)
  );
}

/**
 * Returns true only when `raw` parses as an `http://` URL targeting a non-loopback host.
 * Localhost (`localhost`, `*.localhost`, `127.0.0.0/8`, `::1`, IPv4-mapped loopback), `https://`, and non-HTTP/malformed URLs return false.
 */
export function isInsecureRemoteHttpUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) {
    return false;
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return false;
  }
  if (parsed.protocol !== "http:" || !parsed.hostname) {
    return false;
  }
  return !isLoopbackHost(parsed.hostname);
}
