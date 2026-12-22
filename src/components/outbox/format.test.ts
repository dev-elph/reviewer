import { describe, expect, it } from "vitest";
import { submitKey } from "./format";

const event = (o: Partial<{ key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }>) => ({
  key: "Enter",
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...o,
});

describe("submitKey", () => {
  it("is ⌘↵ queue and ⌘⇧↵ send now on macOS", () => {
    expect(submitKey(event({ metaKey: true }), true)).toBe("queue");
    expect(submitKey(event({ metaKey: true, shiftKey: true }), true)).toBe("sendNow");
    expect(submitKey(event({ ctrlKey: true }), true)).toBeNull();
    expect(submitKey(event({ metaKey: true, ctrlKey: true }), true)).toBeNull();
    expect(submitKey(event({ metaKey: true, altKey: true }), true)).toBeNull();
    expect(submitKey(event({ metaKey: true, key: "a" }), true)).toBeNull();
  });

  it("is Ctrl+Enter and Ctrl+Shift+Enter on Windows", () => {
    expect(submitKey(event({ ctrlKey: true }), false)).toBe("queue");
    expect(submitKey(event({ ctrlKey: true, shiftKey: true }), false)).toBe("sendNow");
    expect(submitKey(event({ metaKey: true }), false)).toBeNull();
    expect(submitKey(event({ ctrlKey: true, altKey: true }), false)).toBeNull();
    expect(submitKey(event({}), false)).toBeNull();
  });
});
