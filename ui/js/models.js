// The models there are to pick from where a message is typed: the newest of
// each kind, strongest first, and then the ones before them.

export const MODELS = [
  ['claude-fable-5-2', 'Fable 5.2'],
  ['claude-opus-5-6', 'Opus 5.6'],
  ['claude-sonnet-5-6', 'Sonnet 5.6'],
  ['claude-haiku-5-5', 'Haiku 5.5'],
  ['claude-opus-5-5', 'Opus 5.5'],
  ['claude-sonnet-5-5', 'Sonnet 5.5'],
];

export const modelName = (id) => MODELS.find(([one]) => one === id)?.[1] || id;
