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

const nonTokenValues = {
  '/^transition/': ['/\\ball\\b/'],
  outline: ['none', '0'],
  'scrollbar-width': ['thin', 'none'],
  '/^(text-align|float|clear)$/': ['left', 'right'],
};
const oklchMix = '/color-mix\\(\\s*in\\s+oklch/i';

/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard', 'stylelint-config-html/svelte'],
  plugins: ['stylelint-declaration-strict-value'],
  referenceFiles: ['src/styles/tokens.css', 'src/styles/properties.css', 'src/styles/icons.css', 'src/styles/exploratory-icons.css'],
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
      'color',
    ],

    'scale-unlimited/declaration-strict-value': [
      [
        'color',
        'background-color',
        '/^border.*-(color|width)$/',
        'outline-color',
        'outline-width',
        'outline-offset',
        'fill',
        'stroke',
        'font-family',
        'font-size',
        'font-weight',
        'line-height',
        '/^border.*radius$/',
        'gap',
        'row-gap',
        'column-gap',
        '/^padding/',
        '/^margin/',
        'transition-duration',
        'transition-delay',
        'transition-timing-function',
        'animation-duration',
        'animation-delay',
        'animation-timing-function',
        'box-shadow',
        'z-index',
      ],
      {
        ignoreValues: [...CSS_KEYWORDS, ...SYSTEM_COLORS],
        expandShorthand: true,
      },
    ],

    'layer-name-pattern': '^(reset|tokens|base|components|views|utilities)$',
    'at-rule-disallowed-list': ['layer', 'property'],
    'declaration-no-important': true,
    'selector-max-id': 0,
    'selector-max-universal': 0,
    'selector-max-combinators': 2,
    'max-nesting-depth': [3, { ignore: ['blockless-at-rules', 'pseudo-classes'] }],

    'property-disallowed-list': [
      '/^(margin|padding|border)-(top|right|bottom|left)(-|$)/',
      '/^(min-|max-)?(width|height)$/',
      'top',
      'right',
      'bottom',
      'left',
    ],

    'declaration-property-value-disallowed-list': {
      ...nonTokenValues,
      // Lengths in declarations are design values. Zero, percentages and grid ratios are structural.
      '/.+/': [oklchMix, '/(?:^|[\\s,(+*/-])(?:\\d*\\.)?\\d+(?:px|r?em|r?lh|ch|ex|cap|cm|mm|in|pt|pc)\\b/i'],
    },
  },
  overrides: [
    {
      files: ['src/styles/index.css'],
      rules: {
        'at-rule-disallowed-list': ['property'],
        'import-notation': 'string',
      },
    },
    {
      files: ['src/styles/tokens.css'],
      rules: {
        'color-no-hex': null,
        'function-disallowed-list': ['oklch', 'oklab', 'lab', 'lch'],
        'scale-unlimited/declaration-strict-value': null,
        'declaration-property-value-disallowed-list': { ...nonTokenValues, '/.+/': [oklchMix] },
        // Source annotations are kept adjacent to their declarations.
        'comment-empty-line-before': null,
      },
    },
    {
      files: ['src/styles/reset.css'],
      rules: {
        'scale-unlimited/declaration-strict-value': null,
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
        'selector-class-pattern': '^pt-[a-z][a-z0-9]*(-[a-z0-9]+)*$',
      },
    },
    {
      files: ['src/styles/utilities.css'],
      rules: {
        'selector-class-pattern': '^u-[a-z][a-z0-9]*(-[a-z0-9]+)*$',
        'declaration-no-important': null,
      },
    },
    {
      files: ['src/**/*.svelte'],
      rules: {
        'selector-pseudo-class-disallowed-list': ['global'],
        'selector-class-pattern': '^(?!pt-|u-)[a-z][a-z0-9]*(-[a-z0-9]+)*$',
      },
    },
  ],
};
