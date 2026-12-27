//! The games the class was told of (D1209): a key for each under
//! `Software\Microsoft\Windows\CurrentVersion\GameUX`, of the machine for
//! `GIS_ALL_USERS` and of the user for `GIS_CURRENT_USER`, named by the
//! game's instance ID, with the path of the file that holds its game
//! definition and its installation folder.

use guest_common::ptr::{start_of, start_of_mut};

use crate::error::{HResult, Win32};
use crate::imports as k;
use crate::registry::{Access, Key, Root};
use crate::text::{Text, same_path, w};
use crate::{GuestPtr, Guid, Handle};

/// `GAME_INSTALL_SCOPE`: for whom a game is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Scope {
    CurrentUser = 2,
    AllUsers = 3,
}

impl Scope {
    const ALL: [Scope; 2] = [Scope::CurrentUser, Scope::AllUsers];

    /// The one a program gives; `None` for another number, `GIS_NOT_INSTALLED`
    /// included.
    pub fn given(scope: u32) -> Option<Scope> {
        Scope::ALL.into_iter().find(|s| *s as u32 == scope)
    }

    fn root(self) -> Root {
        match self {
            Scope::CurrentUser => Root::User,
            Scope::AllUsers => Root::Machine,
        }
    }
}

static GAMES: [u16; 55] = w(r"Software\Microsoft\Windows\CurrentVersion\GameUX\Games");
static GDF_PATH: [u16; 20] = w("ConfigGDFBinaryPath");
static APP_PATH: [u16; 22] = w("ConfigApplicationPath");

/// A key's name: a GUID in braces, with its NUL.
type Name = [u16; 39];

/// A registered game.
pub struct Game {
    scope: Scope,
    name: Name,
    pub instance: Guid,
    /// The file with its definition.
    file: Text,
    folder: Text,
}

impl Game {
    /// The one of the key `name` in `list`, if that is a game's.
    fn read(scope: Scope, list: &Key, name: Name) -> Option<Game> {
        let mut instance = Guid::default();
        if k::IIDFromString(start_of(&name), GuestPtr::of(&mut instance)) != HResult::S_OK {
            return None;
        }
        let (file, folder) = (list.string(&name, &GDF_PATH)?, list.string(&name, &APP_PATH)?);
        Some(Game { scope, name, instance, file, folder })
    }
}

/// The list of games, which this thread has to itself until it is dropped:
/// every program with this prefix shares the registry, and a game is looked for
/// and then registered or removed (D1360). Whoever ends without giving it back
/// leaves it to the next.
pub struct Games(Handle);

impl Games {
    pub fn lock() -> Result<Games, HResult> {
        static NAME: [u16; 21] = w("minwine.GameUX.Games");
        const INFINITE: u32 = u32::MAX;
        const WAIT_FAILED: u32 = u32::MAX;
        let mutex = k::CreateMutexW(GuestPtr::null(), 0, start_of(&NAME));
        if mutex.is_null() {
            return Err(Win32::last().into());
        }
        if k::WaitForSingleObject(mutex, INFINITE) == WAIT_FAILED {
            let e = Win32::last();
            k::CloseHandle(mutex);
            return Err(e.into());
        }
        Ok(Games(mutex))
    }

    /// The first game that is `wanted`.
    fn find(&self, wanted: impl Fn(&Game) -> bool) -> Option<Game> {
        Scope::ALL.into_iter().find_map(|scope| {
            let list = scope.root().open(&GAMES, Access::Read).ok()?;
            list.names().filter_map(|name| Game::read(scope, &list, name)).find(&wanted)
        })
    }

    /// The game with this instance ID.
    pub fn by_instance(&self, instance: &Guid) -> Option<Game> {
        self.find(|g| g.instance == *instance)
    }

    /// The game whose definition is in `file`.
    pub fn by_file(&self, file: GuestPtr<u16>) -> Option<Game> {
        self.find(|g| same_path(&g.file, file))
    }

    /// Register the game of `file` in `folder`, and give its instance ID: the one
    /// it has if it is there already, else `instance`, or a new one for a zero
    /// `instance`. With another game's nothing is registered. Each is a success,
    /// where Learn has S_FALSE for the first (native run 51756426351, D1264);
    /// that Windows registers nothing then is inferred.
    pub fn add(
        &self,
        file: GuestPtr<u16>,
        folder: GuestPtr<u16>,
        scope: Scope,
        instance: Guid,
    ) -> Result<Guid, HResult> {
        if let Some(g) = self.find(|g| same_path(&g.file, file) && same_path(&g.folder, folder)) {
            return Ok(g.instance);
        }
        let mut instance = instance;
        if instance == Guid::default() {
            if k::CoCreateGuid(GuestPtr::of(&mut instance)) != HResult::S_OK {
                return Err(HResult::E_FAIL);
            }
        } else if self.by_instance(&instance).is_some() {
            return Ok(instance);
        }
        let mut name: Name = [0; _];
        if k::StringFromGUID2(GuestPtr::of(&mut instance), start_of_mut(&mut name), name.len() as i32) == 0 {
            return Err(HResult::E_FAIL);
        }
        let list = scope.root().create(&GAMES)?;
        let game = list.create(&name)?;
        let stored = game.set_string(&GDF_PATH, file).and_then(|()| game.set_string(&APP_PATH, folder));
        drop(game);
        if let Err(e) = stored {
            let _ = list.delete(&name);
            return Err(e.into());
        }
        Ok(instance)
    }

    /// Forget `game`.
    pub fn remove(&self, game: &Game) -> Result<(), HResult> {
        Ok(game.scope.root().open(&GAMES, Access::All)?.delete(&game.name)?)
    }
}

impl Drop for Games {
    fn drop(&mut self) {
        k::ReleaseMutex(self.0);
        k::CloseHandle(self.0);
    }
}
