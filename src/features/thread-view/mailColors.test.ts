import { describe, expect, it } from 'vitest';
import { bodyNames, lightOnly } from './mailColors';

describe('lightOnly', () => {
  it('never lets the dark colors of a message apply, and always the light ones', () => {
    const out = lightOnly(
      '<style>@media (prefers-color-scheme: dark){.t{color:#fff}}@media screen and (prefers-color-scheme:light){.l{color:#000}}</style>',
    );
    expect(out).toContain('@media (max-width: 0px){.t{color:#fff}}');
    expect(out).toContain('@media screen and (min-width: 0px){.l{color:#000}}');
  });
  it('covers pictures and whole stylesheets for dark mode', () => {
    expect(lightOnly('<source media="(prefers-color-scheme: dark)" srcset="white-logo.png">')).toBe(
      '<source media="(max-width: 0px)" srcset="white-logo.png">',
    );
  });
  it('leaves what people write alone', () => {
    const text = '<p>We use (prefers-color-scheme: dark) on the site.</p>';
    expect(lightOnly(text)).toBe(text);
  });
});

describe('bodyNames', () => {
  it('reads the class and the id of the page, and nothing that could be ours or harmful', () => {
    expect(bodyNames('<style data-body="dark sift-mail-dark x" data-body-id="page"></style><p>')).toEqual({
      classes: 'dark x',
      id: 'page',
    });
    expect(bodyNames('<p>Hi</p>')).toEqual({ classes: '', id: '' });
  });
});
