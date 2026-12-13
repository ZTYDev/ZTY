/** @type {import('tailwindcss').Config} */
export default {
  content: [
    "./index.html",
    "./src/**/*.{vue,js,ts,jsx,tsx}",
  ],
  theme: {
    extend: {
      colors: {
        surface: {
          1: 'var(--surface-1)',
          2: 'var(--surface-2)',
          3: 'var(--surface-3)',
          4: 'var(--surface-4)',
          5: 'var(--surface-5)',
          card: 'var(--surface-card)',
        },
        brand: {
          DEFAULT: 'var(--primary)',
          inverted: 'var(--color-accent-contrast)',
          shadow: 'var(--color-brand-shadow)',
          highlight: 'var(--color-brand-highlight)',
        },
        highlight: {
          DEFAULT: 'var(--color-brand-highlight)',
          green: 'var(--color-green-highlight)',
          red: 'var(--color-red-highlight)',
          blue: 'var(--color-blue-highlight)',
          orange: 'var(--color-orange-highlight)',
          purple: 'var(--color-purple-highlight)',
        },
        red: { DEFAULT: 'var(--color-red)' },
        green: { DEFAULT: 'var(--color-green)' },
        orange: { DEFAULT: 'var(--color-orange)' },
        blue: { DEFAULT: 'var(--color-blue)' },
        purple: { DEFAULT: 'var(--color-purple)' },
        primary: {
          50: '#f0f9ff',
          100: '#e0f2fe',
          200: '#bae6fd',
          300: '#7dd3fc',
          400: '#38bdf8',
          500: '#0ea5e9',
          600: '#0284c7',
          700: '#0369a1',
          800: '#075985',
          900: '#0c4a6e',
        },
      },
    },
  },
  plugins: [],
}
