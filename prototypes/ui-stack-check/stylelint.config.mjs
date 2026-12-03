const SYSTEM_COLORS = [
  'Canvas',
  'CanvasText',
  'ButtonFace',
  'ButtonText',
  'ButtonBorder',
  'Highlight',
  'HighlightText',
  'GrayText',
  'Field',
  'FieldText',
  'LinkText',
];

const CSS_KEYWORDS = [
  'transparent',
  'currentColor',
  'inherit',
  'initial',
  'unset',
  'revert',
  'revert-layer',
  'none',
  'auto',
  '0',
];

/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard', 'stylelint-config-html/svelte'],
  plugins: ['stylelint-declaration-strict-value'],
  referenceFiles: ['src/styles/tokens.css', 'src/styles/properties.css'],
  rules: {
    'no-unknown-custom-properties': true,

    'color-no-hex': true,
    'color-named': 'never',
    'function-disallowed-list': [
      'rgb',
      'rgba',
      'hsl',
      'hsla',
      'hwb',
      'oklch',
      'oklab',
      'lab',
      'lch',
    ],

    'scale-unlimited/declaration-strict-value': [
      [
        'color',
        'background-color',
        '/border.*-color$/',
        'outline-color',
        'fill',
        'stroke',
        'font-family',
        'font-size',
        'font-weight',
        'line-height',
        'border-radius',
        'gap',
        'row-gap',
        'column-gap',
        '/^padding/',
        '/^margin/',
        'transition-duration',
        'animation-duration',
        'box-shadow',
        'z-index',
      ],
      {
        ignoreValues: [...CSS_KEYWORDS, ...SYSTEM_COLORS],
        expandShorthand: true,
      },
    ],

    'layer-name-pattern': '^(reset|tokens|base|components|views|utilities)$',
    'declaration-no-important': true,
    'selector-max-id': 0,
    'selector-max-combinators': 2,
    'max-nesting-depth': [3, { ignore: ['blockless-at-rules', 'pseudo-classes'] }],

    'property-disallowed-list': [
      'margin-left',
      'margin-right',
      'margin-top',
      'margin-bottom',
      'padding-left',
      'padding-right',
      'padding-top',
      'padding-bottom',
      'top',
      'right',
      'bottom',
      'left',
    ],

    'declaration-property-value-disallowed-list': {
      '/^transition/': ['/\\ball\\b/'],
      outline: ['none', '0'],
      'scrollbar-width': ['thin', 'none'],
      '/.+/': ['/color-mix\\(\\s*in\\s+oklch/i'],
    },
  },
  overrides: [
    {
      files: ['src/styles/index.css'],
      rules: {
        // Allow @import "..." layer(...) in the single manifest
        'import-notation': 'string',
      },
    },
    {
      files: ['src/styles/tokens.css'],
      rules: {
        'color-no-hex': null,
        'function-disallowed-list': ['oklch', 'oklab', 'lab', 'lch'],
        'scale-unlimited/declaration-strict-value': null,
        'at-rule-disallowed-list': ['layer', 'property'],
      },
    },
    {
      files: ['src/styles/reset.css'],
      rules: {
        'scale-unlimited/declaration-strict-value': null,
        'at-rule-disallowed-list': ['layer', 'property'],
      },
    },
    {
      files: ['src/styles/base.css'],
      rules: {
        'at-rule-disallowed-list': ['layer', 'property'],
      },
    },
    {
      files: ['src/styles/properties.css'],
      rules: {
        'at-rule-disallowed-list': ['layer'],
      },
    },
    {
      files: ['src/styles/components/*.css'],
      rules: {
        'at-rule-disallowed-list': ['layer', 'property'],
        'selector-class-pattern': '^pt-[a-z][a-z0-9]*(-[a-z0-9]+)*$',
      },
    },
    {
      files: ['src/styles/utilities.css'],
      rules: {
        'at-rule-disallowed-list': ['layer', 'property'],
        'selector-class-pattern': '^u-[a-z][a-z0-9]*(-[a-z0-9]+)*$',
        'declaration-no-important': null,
      },
    },
    {
      files: ['src/**/*.svelte'],
      rules: {
        'at-rule-disallowed-list': ['layer', 'property'],
        'selector-pseudo-class-disallowed-list': ['global'],
        'selector-class-pattern': '^(?!pt-|u-)[a-z][a-z0-9]*(-[a-z0-9]+)*$',
      },
    },
  ],
};
