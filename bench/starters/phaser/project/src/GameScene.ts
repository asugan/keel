import Phaser from 'phaser';

/** The playing field in world units; the game scales it to fit the window. */
export const FIELD = { width: 320, height: 180 };
export const PLAYER_SIZE = 12;
export const COIN_SIZE = 8;

type Keys = Record<'left' | 'right' | 'up' | 'down' | 'a' | 'd' | 'w' | 's', Phaser.Input.Keyboard.Key>;

/** A player that walks into a coin. Arrow keys or WASD. */
export class GameScene extends Phaser.Scene {
  private player!: Phaser.GameObjects.Rectangle;
  private coin!: Phaser.GameObjects.Rectangle;
  private scoreText!: Phaser.GameObjects.Text;
  private keys!: Keys;
  private score = 0;
  /** Units per second. */
  private speed = 120;
  /** Seeded, so every run places the coins the same way. */
  private rng = new Phaser.Math.RandomDataGenerator(['1']);

  constructor() {
    super('Game');
  }

  create() {
    this.score = 0;
    this.rng = new Phaser.Math.RandomDataGenerator(['1']);
    this.add.rectangle(0, 0, FIELD.width, FIELD.height, 0x282c3a).setOrigin(0);
    this.coin = this.add.rectangle(FIELD.width * 0.75, FIELD.height / 2, COIN_SIZE, COIN_SIZE, 0xf2c94c);
    this.player = this.add.rectangle(FIELD.width / 4, FIELD.height / 2, PLAYER_SIZE, PLAYER_SIZE, 0x5ec4ff);
    this.scoreText = this.add.text(4, 4, 'SCORE 0', {
      fontFamily: 'monospace',
      fontSize: '8px',
      color: '#ffffff',
    });
    this.keys = this.input.keyboard!.addKeys({
      left: 'LEFT',
      right: 'RIGHT',
      up: 'UP',
      down: 'DOWN',
      a: 'A',
      d: 'D',
      w: 'W',
      s: 'S',
    }) as Keys;
  }

  update(_time: number, delta: number) {
    const dt = delta / 1000;
    const k = this.keys;
    const dir = new Phaser.Math.Vector2(
      Number(k.right.isDown || k.d.isDown) - Number(k.left.isDown || k.a.isDown),
      Number(k.down.isDown || k.s.isDown) - Number(k.up.isDown || k.w.isDown),
    ).normalize(); // length 1, so diagonals are not faster
    const half = PLAYER_SIZE / 2;
    this.player.x = Phaser.Math.Clamp(this.player.x + dir.x * this.speed * dt, half, FIELD.width - half);
    this.player.y = Phaser.Math.Clamp(this.player.y + dir.y * this.speed * dt, half, FIELD.height - half);

    const reach = (PLAYER_SIZE + COIN_SIZE) / 2;
    if (Math.abs(this.player.x - this.coin.x) < reach && Math.abs(this.player.y - this.coin.y) < reach) {
      this.score += 1;
      this.scoreText.setText(`SCORE ${this.score}`);
      this.coin.setPosition(
        this.rng.realInRange(COIN_SIZE, FIELD.width - COIN_SIZE),
        this.rng.realInRange(COIN_SIZE, FIELD.height - COIN_SIZE),
      );
    }
  }

  /**
   * The state fields tests read by name (`tests/game.ts`). Add a field for
   * every rule a test checks.
   */
  inspect(): Record<string, number | boolean | string> {
    return {
      'player.x': this.player.x,
      'player.y': this.player.y,
      'coin.x': this.coin.x,
      'coin.y': this.coin.y,
      score: this.score,
      speed: this.speed,
    };
  }
}
