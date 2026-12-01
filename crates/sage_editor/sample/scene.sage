sage-scene v1
mode 2d
schema game.Player 1
schema game.Position 1 x:f32 y:f32
schema game.Size 1 hx:f32 hy:f32
schema game.Velocity 1 x:f32 y:f32
entity 1 "hero"
  c game.Position x=20.0 y=30.0
  c game.Size hx=5.0 hy=5.0
  c game.Velocity x=4.0 y=1.0
  tag game.Player
entity 2 "rock"
  c game.Position x=90.0 y=40.0
  c game.Size hx=8.0 hy=6.0
entity 3 "tree"
  c game.Position x=60.0 y=15.0
  c game.Size hx=3.0 hy=9.0
