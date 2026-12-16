import { describe, expect, it, vi } from "vitest";

import { prepareHardBreakVerticalNavigation } from "@/domains/room/editorVerticalNavigation";

type FakeNode = {
  nodeType: number;
  nodeName: string;
  nodeValue?: string | null;
  parentNode: FakeElement | null;
  previousSibling: FakeNode | null;
  nextSibling: FakeNode | null;
};

type FakeElement = FakeNode & {
  childNodes: FakeNode[];
  contains: (target: unknown) => boolean;
};

function createBodyWithChildren(nodes: FakeNode[]): FakeElement {
  const body: FakeElement = {
    nodeType: 1,
    nodeName: "DIV",
    parentNode: null,
    previousSibling: null,
    nextSibling: null,
    childNodes: nodes,
    contains: (target) => target === body || nodes.includes(target as FakeNode),
  };
  nodes.forEach((node, index) => {
    node.parentNode = body;
    node.previousSibling = index > 0 ? nodes[index - 1] : null;
    node.nextSibling = index + 1 < nodes.length ? nodes[index + 1] : null;
  });
  return body;
}

function fakeElement(nodeName: string): FakeNode {
  return {
    nodeType: 1,
    nodeName,
    parentNode: null,
    previousSibling: null,
    nextSibling: null,
  };
}

function fakeText(text: string): FakeNode {
  return {
    nodeType: 3,
    nodeName: "#text",
    nodeValue: text,
    parentNode: null,
    previousSibling: null,
    nextSibling: null,
  };
}

function keyEvent(
  key: string,
  modifiers: Partial<Pick<KeyboardEvent, "ctrlKey" | "altKey" | "metaKey">> = {},
) {
  return {
    key,
    ctrlKey: false,
    altKey: false,
    metaKey: false,
    ...modifiers,
  };
}

describe("prepareHardBreakVerticalNavigation", () => {
  it("normalizes collapsed ArrowUp from text offset 0 after a hard break onto the parent element", () => {
    const separator = fakeElement("IMG");
    const br = fakeElement("BR");
    const text = fakeText("123");
    const body = createBodyWithChildren([separator, br, text]);
    const collapse = vi.fn();
    const extend = vi.fn();
    const input = { lastFocus: Date.now() };
    const view = {
      dom: body as unknown as HTMLElement,
      root: {
        getSelection: () => ({
          focusNode: text as unknown as Node,
          focusOffset: 0,
          isCollapsed: true,
          collapse,
          extend,
        }),
      } as unknown as Document,
      input,
    };

    prepareHardBreakVerticalNavigation(view, keyEvent("ArrowUp"));

    expect(collapse).toHaveBeenCalledWith(body, 2);
    expect(extend).not.toHaveBeenCalled();
    expect(input.lastFocus).toBe(0);
  });

  it("extends non-collapsed ArrowUp selection without dropping the anchor", () => {
    const br = fakeElement("BR");
    const text = fakeText("123");
    const body = createBodyWithChildren([br, text]);
    const collapse = vi.fn();
    const extend = vi.fn();
    const view = {
      dom: body as unknown as HTMLElement,
      root: {
        getSelection: () => ({
          focusNode: text as unknown as Node,
          focusOffset: 0,
          isCollapsed: false,
          collapse,
          extend,
        }),
      } as unknown as Document,
    };

    prepareHardBreakVerticalNavigation(view, keyEvent("ArrowUp"));

    expect(extend).toHaveBeenCalledWith(body, 1);
    expect(collapse).not.toHaveBeenCalled();
  });

  it("normalizes ArrowDown from the end of a text node before a hard break", () => {
    const text = fakeText("123");
    const br = fakeElement("BR");
    const body = createBodyWithChildren([text, br]);
    const collapse = vi.fn();
    const view = {
      dom: body as unknown as HTMLElement,
      root: {
        getSelection: () => ({
          focusNode: text as unknown as Node,
          focusOffset: 3,
          isCollapsed: true,
          collapse,
        }),
      } as unknown as Document,
    };

    prepareHardBreakVerticalNavigation(view, keyEvent("ArrowDown"));

    expect(collapse).toHaveBeenCalledWith(body, 1);
  });

  it("leaves mid-text carets, non-BR siblings, modifier keys, and non-vertical keys untouched", () => {
    const br = fakeElement("BR");
    const text = fakeText("123");
    const body = createBodyWithChildren([br, text]);
    const collapse = vi.fn();
    const input = { lastFocus: 12345 };
    const makeView = (focusOffset: number) => ({
      dom: body as unknown as HTMLElement,
      root: {
        getSelection: () => ({
          focusNode: text as unknown as Node,
          focusOffset,
          isCollapsed: true,
          collapse,
        }),
      } as unknown as Document,
      input,
    });

    prepareHardBreakVerticalNavigation(makeView(1), keyEvent("ArrowUp"));
    prepareHardBreakVerticalNavigation(makeView(0), keyEvent("ArrowUp", { ctrlKey: true }));
    prepareHardBreakVerticalNavigation(makeView(0), keyEvent("ArrowDown"));
    expect(collapse).not.toHaveBeenCalled();

    input.lastFocus = 99999;
    prepareHardBreakVerticalNavigation(makeView(0), keyEvent("Home"));
    expect(collapse).not.toHaveBeenCalled();
    expect(input.lastFocus).toBe(0);
  });
});
