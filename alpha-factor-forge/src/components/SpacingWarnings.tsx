// The warnings of services/candleSpacing.ts, one per line. Only the sign takes
// the warning colour: as text it is too pale to read in some skins.
import React from 'react';
import { useTheme } from '../theme/ThemeProvider';

export function SpacingWarnings({ warnings }: { warnings: readonly string[] }): React.ReactElement {
  const t = useTheme();
  return (
    <>
      {warnings.map((warning) => (
        <div key={warning} style={{ color: t.color.ink }}>
          <span aria-hidden="true" style={{ color: t.color.warn }}>⚠</span> {warning}
        </div>
      ))}
    </>
  );
}
