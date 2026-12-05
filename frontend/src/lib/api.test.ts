import { describe, expect, it } from "vitest";
import { encodeSetNumber, partImagePath } from "./api";

// These two helpers build URL *paths*, so their output is a contract with the
// backend router: a stray "/" or ":" in the wrong place is a 404 rather than an
// error the user can act on.
describe("encodeSetNumber", () => {
  it("trims and encodes", () => {
    expect(encodeSetNumber(" 10305 ")).toBe("10305");
    expect(encodeSetNumber("10305/../x")).toBe("10305%2F..%2Fx");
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
