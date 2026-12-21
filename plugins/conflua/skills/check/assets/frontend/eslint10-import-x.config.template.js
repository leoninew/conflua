// ESLint 10 + eslint-plugin-import-x template for Vue 3 + TypeScript projects.
// Copy into eslint.config.js and adapt alias, ignores, globals, and rules to the project.
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import js from '@eslint/js'
import pluginVue from 'eslint-plugin-vue'
import tseslint from 'typescript-eslint'
import eslintConfigPrettier from 'eslint-config-prettier'
import { createNodeResolver, importX } from 'eslint-plugin-import-x'
import { createTypeScriptImportResolver } from 'eslint-import-resolver-typescript'
import globals from 'globals'

const __dirname = dirname(fileURLToPath(import.meta.url))
const srcPath = resolve(__dirname, 'src')

export default [
  {
    ignores: ['dist/**', 'node_modules/**', 'coverage/**'],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...pluginVue.configs['flat/recommended'],
  importX.flatConfigs.recommended,
  importX.flatConfigs.typescript,
  {
    files: ['**/*.vue'],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
      },
    },
  },
  {
    files: ['**/*.{js,cjs,mjs,ts,cts,mts,tsx,vue}'],
    languageOptions: {
      ecmaVersion: 'latest',
      sourceType: 'module',
      globals: globals.browser,
    },
    settings: {
      'import-x/resolver-next': [
        createTypeScriptImportResolver({
          alwaysTryTypes: true,
          project: './tsconfig.json',
        }),
        // Keep this when the project uses a simple @ -> src alias.
        // unrs resolver expects absolute alias targets here.
        createNodeResolver({
          alias: { '@': [srcPath] },
          extensions: ['.ts', '.tsx', '.vue', '.js', '.jsx', '.json'],
        }),
      ],
      'import-x/core-modules': [],
    },
    rules: {
      'import-x/no-unresolved': 'error',

      'vue/multi-word-component-names': 'off',
      'vue/no-v-html': 'warn',
      'vue/require-default-prop': 'off',
      'vue/require-explicit-emits': 'warn',
      'vue/no-unused-refs': 'warn',
      'vue/custom-event-name-casing': [
        'error',
        'kebab-case',
        { ignores: ['update:modelValue'] },
      ],

      '@typescript-eslint/no-unused-vars': ['warn', { argsIgnorePattern: '^_' }],
      '@typescript-eslint/no-explicit-any': 'warn',
      '@typescript-eslint/no-non-null-assertion': 'warn',

      'no-console': ['warn', { allow: ['warn', 'error'] }],
      'no-debugger': 'warn',
      'prefer-const': 'warn',
      'no-var': 'error',
    },
  },
  eslintConfigPrettier,
]
