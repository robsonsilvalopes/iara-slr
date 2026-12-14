/** Foca o elemento quando ele aparece (o atributo `autofocus` não vale para elementos inseridos depois do carregamento). */
export function focusOnMount(node: HTMLElement): void {
  requestAnimationFrame(() => node.focus());
}
