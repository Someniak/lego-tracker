import { describe, expect, it } from "vitest";
import { encodeSetNumber, partImagePath, setImagePath } from "./api";

// These helpers build URL *paths*, so their output is a contract with the
// backend router: a stray "/" or ":" in the wrong place is a 404 rather than an
// error the user can act on.
describe("encodeSetNumber", () => {
  it("trims and encodes", () => {
    expect(encodeSetNumber(" 10305 ")).toBe("10305");
    expect(encodeSetNumber("10305/../x")).toBe("10305%2F..%2Fx");
  });
});

describe("setImagePath", () => {
  it("normalises a bare number to the -1 variant", () => {
    // Every set image CDN keys on 10305-1; the bare form 404s on two of three.
    expect(setImagePath("10305")).toBe("/api/catalog/image/set/10305-1");
  });

  it("leaves an explicit variant alone", () => {
    expect(setImagePath("375-2")).toBe("/api/catalog/image/set/375-2");
  });

  it("trims", () => {
    expect(setImagePath(" 10305 ")).toBe("/api/catalog/image/set/10305-1");
  });
});

describe("partImagePath", () => {
  it("keys on the part number and the colour NAME, not an id", () => {
    // The backend resolves the name through one colour table. Passing an id here
    // is what caused wrong-coloured pictures to be cached forever.
    expect(partImagePath("3001", "Red")).toBe("/api/catalog/image/part/3001%3ARed");
  });

  it("survives a colour name with a space", () => {
    // A raw space would truncate the path segment.
    const path = partImagePath("3062b", "Light Bluish Gray");
    expect(path).not.toContain(" ");
    expect(decodeURIComponent(path.split("/").pop() ?? "")).toBe("3062b:Light Bluish Gray");
  });

  it("trims both halves", () => {
    expect(partImagePath(" 3001 ", " Red ")).toBe("/api/catalog/image/part/3001%3ARed");
  });
});
