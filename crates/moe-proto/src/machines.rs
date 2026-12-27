//! The machines that run tasks, what this computer runs at once, and the plugins (card MOE-1224, stage 7 of the Rune app).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `ListMachines`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machines {
    /// The user's list, by name.
    pub machines: Vec<MachineInfo>,
    /// Why the list could not be read; it is left as it is until someone mends the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The most tasks at once a project may have on a machine.
    pub max_slots: u32,
    pub this_computer: ThisComputer,
    /// The other computers of the person's account, by name: a project may run its tasks on them too, with no address (ADR 0206). One that is in
    /// the list is not here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub of_account: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineInfo {
    pub name: String,
    /// `user@host`, or a name of the SSH configuration.
    pub address: String,
    /// How many tasks of a project run there at once, for the projects with more than one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, u32>,
}

/// What the host's own computer runs at once. Written by `SetPreference`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThisComputer {
    pub cores: u32,
    pub heavy_slots: u32,
    pub max_heavy_slots: u32,
    pub gate_slots: u32,
    pub max_gate_slots: u32,
    /// The cores the builds share; 0 lets each build take what it wants.
    pub build_cores: u32,
}

/// A machine as the list names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineAddress {
    pub name: String,
    pub address: String,
}

/// One change to the list (`EditMachines`). `from` and `machine` are what the client saw: a line changed meanwhile is left alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MachineEdit {
    Add { machine: MachineAddress },
    Edit { from: MachineAddress, to: MachineAddress },
    Remove { machine: MachineAddress },
}

/// `TestMachine`, of a machine that answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineTest {
    pub git: bool,
    pub cargo: bool,
    /// Free bytes where the code and the builds go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<u64>,
}

/// `GetMachineSetup`: what is missing to have a Moe running on the machine, and the command for each step. Nothing is run or installed: the
/// person does it in a terminal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineSetup {
    /// What the machine is (`Linux x86_64`).
    pub system: String,
    pub steps: Vec<SetupStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupStep {
    /// `install` (the daemon, paired with this computer), `service` (it starts by itself) or `linger` (it stays when nobody is logged in).
    pub step: String,
    pub done: bool,
    /// The whole line, for this computer's terminal.
    pub command: String,
}

/// `ListPlugins`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugins {
    pub plugins: Vec<PluginInfo>,
    /// Where the user's own are.
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// It came with Moe.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    pub enabled: bool,
    /// Why it did not load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What it may do once it is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// `CreatePlugin`: the folder it was made in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCreated {
    pub path: String,
}
