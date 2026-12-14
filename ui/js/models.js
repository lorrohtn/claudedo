// The models there are to pick from where a message is typed, strongest first.

export const MODELS = [
  ['claude-opus-5-5', 'Opus 5.5'],
  ['claude-sonnet-5-5', 'Sonnet 5.5'],
  ['claude-haiku-5-5', 'Haiku 5.5'],
];

export const modelName = (id) => MODELS.find(([one]) => one === id)?.[1] || id;
