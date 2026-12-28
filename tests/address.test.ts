import { expect, test } from "vitest";
import { livePage, parseAddress } from "../src/lib/address";

test("builds the address of a page of the folder", () => {
  expect(livePage(5500, "C:\\Sito", null)).toBe("http://127.0.0.1:5500/");
  expect(livePage(5500, "C:\\Sito", "C:\\Sito\\index.html")).toBe("http://127.0.0.1:5500/index.html");
  expect(livePage(5501, "C:\\Sito\\", "c:\\sito\\a b\\c#1.html")).toBe("http://127.0.0.1:5501/a%20b/c%231.html");
  // A file outside the folder is not served.
  expect(livePage(5500, "C:\\Sito", "C:\\Sito2\\index.html")).toBe("http://127.0.0.1:5500/");
});

test("completes the address typed by the user", () => {
  expect(parseAddress(" example.com ")).toBe("https://example.com/");
  expect(parseAddress("http://example.com/a?b=c#d")).toBe("http://example.com/a?b=c#d");
  expect(parseAddress("localhost:8000/x")).toBe("http://localhost:8000/x");
  expect(parseAddress("127.0.0.1:5500")).toBe("http://127.0.0.1:5500/");
  expect(parseAddress("example.com:8443")).toBe("https://example.com:8443/");
  expect(parseAddress("localhost.example.com")).toBe("https://localhost.example.com/");
});

test("refuses what is not a web address", () => {
  for (const text of ["", "  ", "due parole", "javascript:alert(1)", "file:///C:/", "data:text/html,x", "C:\\Sito\\index.html", "http://tauri.localhost/", "ipc.localhost"]) {
    expect(parseAddress(text), text).toBeNull();
  }
});
