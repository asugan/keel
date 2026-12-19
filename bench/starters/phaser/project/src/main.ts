import Phaser from 'phaser';
import { FIELD, GameScene } from './GameScene';
import { installTestHooks } from './testing';

const game = new Phaser.Game({
  type: Phaser.AUTO,
  parent: 'game',
  width: FIELD.width,
  height: FIELD.height,
  backgroundColor: '#181a22',
  pixelArt: true,
  scale: { mode: Phaser.Scale.FIT, autoCenter: Phaser.Scale.CENTER_BOTH },
  scene: [GameScene],
});

installTestHooks(game);
