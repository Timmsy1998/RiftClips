const before = document.querySelector('#before');
const after = document.querySelector('#after');
const track = document.querySelector('.track');
const wave = document.querySelector('.wave');

// Example waveform for a 60-second window around the event.
for (let i = 0; i < 90; i++) {
  const bar = document.createElement('i');
  const intensity = 32 + 60 * Math.exp(-(((i - 60) / 14) ** 2));
  bar.style.height = 6 + Math.abs(Math.sin(i * 4.4) * Math.cos(i * .17)) * intensity + '%';
  wave.append(bar);
}
track.querySelector('.selection').append(wave.cloneNode(true));

function seconds(value) {
  return value + (value === 1 ? ' second' : ' seconds');
}

function preview() {
  const start = before.valueAsNumber;
  const end = after.valueAsNumber;
  track.style.setProperty('--left', (40 - start) / 60 * 100 + '%');
  track.style.setProperty('--right', (20 - end) / 60 * 100 + '%');
  document.querySelector('#lead').textContent = start + ' s';
  document.querySelector('#tail').textContent = end + ' s';
  before.setAttribute('aria-valuetext', seconds(start));
  after.setAttribute('aria-valuetext', seconds(end));
  document.querySelector('output').value = seconds(start + end);
}
before.addEventListener('input', preview);
after.addEventListener('input', preview);
preview();

document.querySelectorAll('.interactive').forEach(element => element.hidden = false);

const plays = [
  { title: 'pentakills', label: 'Pentakill', icon: 'swords' },
  { title: 'Baron steals', label: 'Baron steal', icon: 'monster' },
  { title: 'close escapes', label: 'Close escape', icon: 'heart' },
];
const headline = document.querySelector('.headline');
const eventName = document.querySelector('#event');
const timing = document.querySelector('#timing');
const motion = document.querySelector('#motion');
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
let paused = reduced.matches;
let visible = false;
let current = 0;
let timer;

function nextPlay() {
  current = (current + 1) % plays.length;
  const play = plays[current];
  eventName.querySelector('span').textContent = play.title;
  eventName.dataset.icon = play.icon;
  document.querySelector('#play').textContent = play.label;
  track.querySelector('b').textContent = play.label;
  for (const element of [headline, document.querySelector('.notification')]) {
    element.animate(
      [{ opacity: 0, transform: 'translateY(12px)' }, { opacity: 1, transform: 'translateY(0)' }],
      { duration: 420, easing: 'ease-out' }
    );
  }
}

// Stop rotating while the example is offscreen or someone is adjusting it.
function updateMotion() {
  clearInterval(timer);
  document.documentElement.classList.toggle('paused', paused);
  motion.title = paused ? 'Resume animations' : 'Pause animations';
  motion.setAttribute('aria-label', motion.title);
  if (visible && !paused && !document.hidden && !timing.matches(':focus-within')) {
    timer = setInterval(nextPlay, 5500);
  }
}

new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  updateMotion();
}).observe(headline);
motion.addEventListener('click', () => {
  paused = !paused;
  updateMotion();
});
reduced.addEventListener('change', () => {
  paused = reduced.matches;
  updateMotion();
});
document.addEventListener('visibilitychange', updateMotion);
timing.addEventListener('focusin', updateMotion);
timing.addEventListener('focusout', updateMotion);
motion.hidden = false;
updateMotion();
