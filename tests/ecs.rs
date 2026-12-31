//! The ECS as a game uses it: derives, a plugin, systems, and changes made from inside them.
use tachyon3d::*;
use tachyon3d::app::{AppT3D, Plugin};
use tachyon3d::ecs::{Commands, ECSPlugin, EntityKey, Query, World};
use tachyon3d::schedule::executors::{Executor, multi::MultiThreadedExecutor};
use tachyon3d::systems::variadics::SystemMethods;
use tachyon3d_internal::app::plugin::AppPluginAccess;

/// More than one
/// line of comment
#[derive(Component)]
#[derive(Clone, Copy)]
pub(crate) struct Position { x: f64, y: f64 }
#[derive(Component)]
struct Speed { x: f64, y: f64 }
#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Mood { Calm, Angry }
#[derive(Resource)]
struct Gravity(f64);

struct Update;
struct Physics;

// Reviewed, will be working on expanding this physics plugin
impl Plugin for Physics {
    fn build(self, app: &mut AppPluginAccess) {
        app.add_resource(Gravity(-10.0)).add_systems(Update, (fall, land).order());
    }
}

fn fall(mut bodies: Query<(&mut Position, &mut Speed)>, gravity: &Gravity) {
    for (position, speed) in &mut bodies {
        speed.y += gravity.0 * 0.1;
        position.x += speed.x * 0.1;
        position.y += speed.y * 0.1;
    }
}

fn land(bodies: Query<(EntityKey, &Position)>, commands: Commands) {
    for (key, position) in &bodies {
        if position.y <= 0.0 {
            commands.remove_component::<Speed>(key);
            commands.add_components(key, Mood::Angry);
        }
    }
}

#[test]
// Human Reviewed - Good, rust rover shouldn't be marking the assert_eq as invalid, that is correct
fn a_ball_falls_and_lands() {
    let mut app = AppT3D::new();
    app.install(ECSPlugin)
        .add_schedule(Update, Executor::MultiThreaded(MultiThreadedExecutor::with_threads(3)))
        .add_plugins(Physics);
    let world = app.resources.get_mut::<World>().unwrap();
    let ball = world.spawn_with((Position { x: 0.0, y: 5.0 }, Speed { x: 1.0, y: 0.0 }, Mood::Calm));
    let mut steps = 0;
//
    while app.resources.get::<World>().unwrap().has::<Speed>(ball) {
        app.run(Update);
        steps += 1;
        assert!(steps < 100);
    }
    let world = app.resources.get::<World>().unwrap();
    assert_eq!((steps, world.get::<Mood>(ball)), (10, Some(&Mood::Angry)));
    assert!((world.get::<Position>(ball).unwrap().x - 1.0).abs() < 1e-9);
}
