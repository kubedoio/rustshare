import tailwindcss from '@tailwindcss/vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import path from 'node:path';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		tailwindcss(),
		{
			name: 'excalidraw-local-font-fallback',
			enforce: 'pre',
			transform(code, id) {
				if (!id.includes('/node_modules/@excalidraw/excalidraw/dist/prod/')) return;
				if (!code.includes('ASSETS_FALLBACK_URL') || !code.includes('https://esm.sh/')) return;
				// The vendored fallback must stay on-origin for installs without external font access.
				return code.replace(
					/https:\/\/esm\.sh\/.*?\/dist\/prod\//,
					() => '${window.location.origin}/excalidraw-assets/'
				);
			}
		},
		sveltekit({
			preprocess: vitePreprocess(),
			csp: {
				mode: 'hash',
				directives: {
					'default-src': ['self'],
					'script-src': ['self'],
					'style-src': ['self'],
					// Mermaid creates a style element from its rendered diagram CSS.
					'style-src-elem': ['self', 'unsafe-inline'],
					'style-src-attr': ['unsafe-inline'],
					'img-src': ['self', 'data:', 'blob:'],
					'font-src': ['self'],
					'connect-src': ['self', 'wss:'],
					'object-src': ['none'],
					'base-uri': ['self'],
					'form-action': ['self'],
					'worker-src': ['self', 'blob:']
				}
			},
			adapter: adapter({
				pages: 'build',
				assets: 'build',
				fallback: '200.html',
				strict: false
			})
		})
	],
	resolve: {
		alias: {
			$lib: path.resolve(import.meta.dirname, 'src/lib'),
			daisyui: 'daisyui/index.js'
		}
	},
	server: {
		proxy: {
			'/api': {
				target: 'http://localhost:8080',
				changeOrigin: true
			}
		}
	}
});
