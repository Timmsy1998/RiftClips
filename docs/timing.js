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

function preview() {
  const start = before.valueAsNumber;
  const end = after.valueAsNumber;
  track.style.setProperty('--left', (40 - start) / 60 * 100 + '%');
  track.style.setProperty('--right', (20 - end) / 60 * 100 + '%');
  document.querySelector('#lead').textContent = start + ' s';
  document.querySelector('#tail').textContent = end + ' s';
  document.querySelector('output').value = start + end + (start + end === 1 ? ' second' : ' seconds');
}
before.addEventListener('input', preview);
after.addEventListener('input', preview);
preview();
