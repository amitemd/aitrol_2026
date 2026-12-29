import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

export default defineConfig({
    plugins: [vue()],
    publicDir: false,
    define: { 'process.env.NODE_ENV': JSON.stringify('production') },
    build: {
        outDir: '../../../public',
        emptyOutDir: false,
        lib: {
            entry: 'app.ts',
            formats: ['es'],
            fileName: () => 'inertia-formularios.js',
        },
    },
});
