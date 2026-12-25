import { describe, expect, it } from "vitest";
import { isInsecureRemoteHttpUrl } from "../providerUrl.ts";

describe("isInsecureRemoteHttpUrl", () => {
  it("flags remote http:// URLs", () => {
    expect(isInsecureRemoteHttpUrl("http://example.com/v1")).toBe(true);
    expect(isInsecureRemoteHttpUrl("http://api.example.org:8080/v1")).toBe(true);
    expect(isInsecureRemoteHttpUrl("http://192.168.1.25:11434")).toBe(true);
    expect(isInsecureRemoteHttpUrl("  HTTP://remote.internal/v1  ")).toBe(true);
  });

  it("allows loopback http:// URLs without warning", () => {
    expect(isInsecureRemoteHttpUrl("http://localhost:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://LOCALHOST:1234/v1")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://localhost.:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://ollama.localhost:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://127.0.0.1:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://127.0.0.2:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://[::1]:11434")).toBe(false);
    expect(isInsecureRemoteHttpUrl("http://[::ffff:127.0.0.1]:11434")).toBe(false);
  });

  it("flags malformed multi-dot or leading-dot localhost variants as non-loopback", () => {
    expect(isInsecureRemoteHttpUrl("http://.localhost:11434")).toBe(true);
    expect(isInsecureRemoteHttpUrl("http://localhost..:11434")).toBe(true);
    expect(isInsecureRemoteHttpUrl("http://127.0.0.1..:11434")).toBe(true);
  });

  it("returns false for https://, non-HTTP schemes, and malformed inputs", () => {
    expect(isInsecureRemoteHttpUrl("https://api.openai.com/v1")).toBe(false);
    expect(isInsecureRemoteHttpUrl("https://example.com")).toBe(false);
    expect(isInsecureRemoteHttpUrl("file:///etc/passwd")).toBe(false);
    expect(isInsecureRemoteHttpUrl("javascript:alert(1)")).toBe(false);
    expect(isInsecureRemoteHttpUrl("")).toBe(false);
    expect(isInsecureRemoteHttpUrl("not a url")).toBe(false);
  });
});
