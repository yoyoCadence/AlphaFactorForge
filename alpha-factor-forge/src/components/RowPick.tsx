// The keyboard way to pick a clickable table row. Leave `selected` out when a
// click opens something elsewhere and the row does not stay picked. It has no handler of its own:
// its click bubbles to the row, which the mouse can still click anywhere.
import React from 'react';

export function RowPick({ selected, label, children }: { selected?: boolean; label: string; children: React.ReactNode }): React.ReactElement {
  return (
    <button
      type="button"
      aria-pressed={selected}
      aria-label={label}
      style={{ padding: 0, border: 0, background: 'none', boxShadow: 'none', textDecoration: 'underline', textUnderlineOffset: 2, cursor: 'pointer' }}
    >
      {children}
    </button>
  );
}
