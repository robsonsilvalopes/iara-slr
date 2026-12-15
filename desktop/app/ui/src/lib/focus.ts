/** Focuses the element when it appears (the `autofocus` attribute does not work for elements inserted after loading). */
export function focusOnMount(node: HTMLElement): void {
  requestAnimationFrame(() => node.focus());
}
