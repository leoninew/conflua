import { createRenderer, defineComponent, h, nextTick, type Component } from "vue";

import { createAppI18n } from "@/i18n";

type TestNode = {
  tag: string;
  value: string;
  props: Record<string, unknown>;
  children: TestNode[];
  parent: TestNode | null;
};

function node(tag: string, value = ""): TestNode {
  return { tag, value, props: {}, children: [], parent: null };
}

function detach(child: TestNode): void {
  if (child.parent) {
    child.parent.children.splice(child.parent.children.indexOf(child), 1);
    child.parent = null;
  }
}

const renderer = createRenderer<TestNode, TestNode>({
  createElement: (tag) => node(tag),
  createText: (value) => node("#text", value),
  createComment: () => node("#comment"),
  setText: (target, value) => {
    target.value = value;
  },
  setElementText: (target, value) => {
    target.children = [];
    target.value = value;
  },
  patchProp: (target, key, _previous, value) => {
    target.props[key] = value;
  },
  insert: (child, parent, anchor) => {
    detach(child);
    parent.children.splice(
      anchor ? parent.children.indexOf(anchor) : parent.children.length,
      0,
      child,
    );
    child.parent = parent;
  },
  remove: detach,
  parentNode: (target) => target.parent,
  nextSibling: (target) =>
    target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
});

export function mountComponent(component: Component, props?: Record<string, unknown>) {
  const root = node("root");
  const app = renderer.createApp(component, props);
  app.use(createAppI18n());
  app.mount(root);
  return { root, unmount: () => app.unmount() };
}

export function findNodes(root: TestNode, predicate: (target: TestNode) => boolean): TestNode[] {
  return [
    ...(predicate(root) ? [root] : []),
    ...root.children.flatMap((child) => findNodes(child, predicate)),
  ];
}

export function textContent(root: TestNode): string {
  return root.value + root.children.map(textContent).join("");
}

export async function dispatch(
  target: TestNode,
  event: string,
  payload: unknown = {},
): Promise<void> {
  const handler = target.props[event];
  if (typeof handler !== "function") {
    throw new Error(`Missing ${event} handler on ${target.tag}`);
  }
  handler(payload);
  await nextTick();
}

export const InputStub = defineComponent({
  props: { modelValue: { type: String, required: true } },
  emits: ["update:modelValue"],
  setup(props, { emit }) {
    return () =>
      h("input", {
        value: props.modelValue,
        onInput: (value: string) => emit("update:modelValue", value),
      });
  },
});
