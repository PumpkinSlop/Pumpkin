use pumpkin_util::PermissionLvl;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::color::NamedColor;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::plugin::energy::with_energy;

const DESCRIPTION: &str = "Reads Pumpkin Flux stored at a block.";
const PERMISSION: &str = "pumpkin:command.pf";
const LOOK_DISTANCE: f64 = 5.0;

enum Mode {
    Look,
    Pos,
}

struct GetExecutor(Mode);

impl CommandExecutor for GetExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context.source.world();
        let pos = match self.0 {
            Mode::Look => {
                let player = context.source.player_or_err()?;
                let Some(pos) = player.get_target_block(world, LOOK_DISTANCE) else {
                    context.source.send_feedback(
                        TextComponent::text("No block in range.").color_named(NamedColor::Red),
                        false,
                    );
                    return Ok(0);
                };
                pos
            }
            Mode::Pos => BlockPosArgumentType::get_block_pos(context, "pos")?,
        };
        report_storage(context, pos);
        Ok(1)
    }
}

fn report_storage(context: &CommandContext, pos: BlockPos) {
    let world = context.source.world();
    let storage = with_energy(|registry| registry.get(world.uuid, pos));
    if let Some(storage) = storage {
        context.source.send_feedback(
            TextComponent::text(format!(
                "PF at {}, {}, {}: {}/{} (in {} / out {})",
                pos.0.x,
                pos.0.y,
                pos.0.z,
                storage.stored,
                storage.capacity,
                storage.max_insert,
                storage.max_extract,
            )),
            false,
        );
        return;
    }
    context.source.send_feedback(
        TextComponent::text(format!(
            "No Pumpkin Flux storage at {}, {}, {}.",
            pos.0.x, pos.0.y, pos.0.z
        ))
        .color_named(NamedColor::Red),
        false,
    );
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("pf", DESCRIPTION).requires(PERMISSION).then(
            literal("get")
                .executes(GetExecutor(Mode::Look))
                .then(argument("pos", BlockPosArgumentType).executes(GetExecutor(Mode::Pos))),
        ),
    );
}
