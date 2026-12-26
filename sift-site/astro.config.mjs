import { defineConfig } from 'astro/config';
import sitemap from '@astrojs/sitemap';

export default defineConfig({
  redirects: { '/benchmarks': '/' },
  output: 'static',
  site: 'https://www.usesift.xyz',
  integrations: [
    // Without dates: the time of a build says nothing about a page.
    sitemap({ filter: (page) => !/\/(benchmarks|404)\/?$/.test(page) }),
  ],
});
