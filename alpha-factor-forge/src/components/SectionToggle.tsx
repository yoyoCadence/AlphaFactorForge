// The 展開 / 收合 button of a collapsible section. The page has several, so each
// one names its section to assistive technology.
import React from 'react';
import { makeStyles } from './panelStyles';
import { useTheme } from '../theme/ThemeProvider';

export interface SectionToggleProps {
  testId: string;
  /** Name of the section, as its heading says it. */
  name: string;
  open: boolean;
  onToggle: () => void;
}

export function SectionToggle({ testId, name, open, onToggle }: SectionToggleProps): React.ReactElement {
  const S = makeStyles(useTheme());
  const action = open ? '收合' : '展開';
  return (
    <button type="button" data-testid={testId} aria-expanded={open} aria-label={`${action}${name}`} style={{ ...S.btnGhost, padding: '3px 10px' }} onClick={onToggle}>
      {action}
    </button>
  );
}
