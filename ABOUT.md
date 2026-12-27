# about tnom

tnom is a private messenger for personal conversations and groups. you
start a conversation by sharing an invitation. you do not need a phone
number, a public username, or an account with a central service.

the idea is simple: your friends, your work group, and a community you
belong to do not need a shared view of your life. tnom gives each chat a
separate identity, so joining one conversation does not give its members a
common account identifier to find you in another. this separation is from
the other members, not from the operator of your server: the server can
tell which of its chats are yours.

tnom is still in development. its source code is public, but there is no
release to install, and it is not ready for everyday use that you depend
on. there is a Mac app, a terminal app for macOS and Linux, and an iPhone
app. the iPhone app is part of the first release, but it is not in the App
Store. the local installation command keeps the installed iPhone profile
and leaves the app closed.

## your conversations, on your terms

you choose who receives an invitation to talk to you. there is no public
directory where strangers can look up your account. a personal invitation
works once; keep it private until the intended person has used it.

you can give a chat or a member a name that only you see. in a group, you
can also choose a name for others to see. using the same name in several
groups can reveal that you are the same person. separate identities cannot
hide details that you share in your messages.

messages have end-to-end encryption: only the people and devices in the
conversation have the keys to read them. the server carries encrypted
messages between you. it does not have the keys to read their contents.
your local message history and drafts are also encrypted and protected by
your profile password.

you can run your own server or use one that someone else operates. running
a server gives you control over its operation, and also makes you
responsible for keeping it available and up to date. people who use that
server do not each need to run one.

## starting a conversation

in the current version, first get a code from the person who runs your
server. there are two kinds. a server code (it starts with `ims1:`) is the
same for everyone on that server. it contains a secret, so share it only
through a trusted channel. a voucher (it starts with `tnom:`) is made for
one person and works once. both the terminal app and the Mac app accept a
voucher at setup. enter the code when you set up tnom and choose a profile
password. if setup with a voucher stops because the server did not answer,
enter the same voucher again: it is not lost.

to start a personal chat:

1. create a one-time invitation and send it to your friend through another
   channel.
1. your friend accepts the invitation in tnom.
1. compare the verification code with your friend in person or through an
   independent channel you trust. then confirm the match in tnom.

an invitation lets someone join; it does not prove who they are. the
comparison helps you check that the chat belongs to the person you
intended. a display name alone is not proof, and the server cannot mark
someone as verified for you.

once connected, write and receive messages, search your conversation, and
return to saved drafts. delivery receipts distinguish a message received by
your friend's client from one accepted by the server. they do not prove
that your friend has read it.

saved messages are a chat with yourself: notes that only your own devices
can read.

## a place for your group

groups can have owners, administrators, members, and people who only read.
an owner can choose which actions administrators may take.

invite someone with a one-time code, or share a link with a limited
lifetime and number of uses. a one-time code admits one person without a
separate approval. each request through a link needs approval from the
owner or an administrator with permission to invite.

the conversation shows changes such as people joining or leaving and roles
changing. people with the right permissions can remove members or delete
messages. a local name helps you recognize someone without changing what
the rest of the group sees. a group can have up to 300 members.

you can set or clear the displayed name you give other people in a group.
clearing it must not restore an old copy from another device. use current
builds on your devices so that they agree on name changes and removals.
older clients can still show a nonempty name; an old receiver may need an
update to remove a stale name copied on another device.

## using tnom on your devices

on iPhone, starting a vertical scroll in a chat row closes its revealed
delete or leave action.

the iOS Settings screen is being moved to standard iPhone navigation.
Appearance, Connection, and Devices are connected; remaining live checks
are tracked in GitHub Issues. Connection lists your servers with a short
status below each name. a direct server can become Connected while an onion
server still waits for Tor. each Connected status needs a server reply. tap
a server to see its address and connection status or use Reconnect. for an
onion server, its settings include a Snowflake switch, Tor progress, and
custom bridge input without another page. Reconnect shows progress and
keeps its confirmed result or failure visible. tapping the connection
status in the chat header opens Connection directly; Back returns to the
chat or list where you opened it. the pencil next to a server's Name edits
its name on this device. native pages keep your theme. Appearance separates
the light/dark theme from the chat background color; background colors do
not recolor menus. device rows show their registration date and identity,
so equal names are distinct. successful link authorization opens the QR on
its own screen. theme changes show a saving state and report a failed save.

the welcome and password screens use the same icon as the app. your Saved
messages keeps its name and its place; you can edit and delete individual
notes. on iOS, deleted messages disappear from the conversation without a
Message deleted placeholder. deleting a saved note says Delete and explains
that it removes the note on your own devices. message text keeps the full
width of its bubble. the time moves below it when needed, so it does not
force words to break early.

on iOS, Connecting appears in the header while a connection is pending,
also when the app tries again or starts Tor. tap it for each server and the
reason for waiting. after a pause, the app checks the connection again; the
last online state is not a new confirmation. the header keeps its height,
and the online mark stays beside Chats when connected.

on iOS, Send uses a system button with standard press feedback. sending
keeps the message keyboard open.

on iOS, the circular ellipsis in Chats opens the native actions menu beside
the button, including when you use larger system text. the chat header uses
the same kind of menu, with actions for your role. pulling down the Chats
list reveals a hidden first search row that scrolls with the chats, without
opening the keyboard. tap it to activate search in the header. active
search replaces the header and ellipsis in Chats and inside a chat; closing
search restores them.

on iOS, Invite someone opens a full-screen page like chat Info. it shows
which server you chose and whether the invitation gives a private chat or
also server access. a failed attempt shows its reason above the keyboard
and keeps your fields so you can retry. the result shows the compact code
above a square QR image on a plain page. copy and share keep the full code.

on every client, connection state and the move of older messages are shown
separately. you can see which servers work, which are unavailable, and
whether history is waiting or arriving. open Status for each server and
known chat delays. the app shows completion only after it checks the final
part during the current open session. there is no estimated percentage.

the Mac app has a chat list, a message view, search, and controls for
invitations and groups. you can open a chat in its own window and use the
app with the keyboard. the terminal app offers the same core chat features
through typed commands.

you can link another device with a one-time code and a six-digit
comparison. it then joins your chats, and the older messages of each chat
move to it. the names that you gave, the verified marks, and what you have
read stay the same on all your devices. leaving or deleting a chat applies
to all your linked devices. one of your devices can remove another, for
example a lost one: the removed device leaves your chats and cannot read
the new messages in them.

when the iPhone app keeps an unlocked profile in the background, returning
to it restarts the old Tor connection automatically and keeps your bridge
choice.

## a backup of your messages

a backup is one encrypted file with your chats and saved messages. first
make a recovery key on your main device: tnom shows 24 words one time, and
you write them on paper. on a computer, choose a folder, and tnom writes a
new file each week and soon after a new chat, while it runs. on iPhone,
tnom reminds you once a week and after a new chat, and you save the file
where you want.

when you lost all your devices, choose "Restore from a backup" at the first
start of a new one, pick the file, and enter the words. the old messages
show at once, with no network. then tnom asks each chat to let you back in.
nobody has to approve it, but another member who can write has to be
online, so it can take from minutes to days. until then you can only read
the chat. a guide "What happens now" tells each step, and you can open it
again. each chat shows what it waits for.

what comes back:

- the messages of the file, your saved messages, the names, and the marks
  of the persons that you verified;
- your place in each chat, with the same role in a group, and the right to
  write;
- your access to the servers, if you had it.

what does not come back:

- messages between the last backup and your return;
- a chat that is newer than the backup, a chat whose keys changed after it,
  and a group that you could only read: ask a member for a new invitation;
- a chat in which nobody else is left, or whose only other person lost all
  devices too, and a chat on a server that is gone or that deleted it after
  8 weeks with no use. the old messages stay;
- a group in which all others can only read: a reader cannot let you back
  in. so give a second person the right to write, or make them an admin,
  before you lose a device.

when your chats are back, make a new recovery key and save a new backup.
the old file works one time only: the chats change their keys after your
return, so it cannot bring you back a second time. tnom reminds you at each
start until a new file is saved.

all your other devices leave the chats after a restore, and such a device
says "This profile was restored on another device". if one of them still
works, do not restore: link a new device from it.

for this, all your devices and the other members need the new version of
tnom. while a member who can write has an older one, your return waits, and
the other members see who must update. nobody notices an older version of a
member who can only read, or on a second device of a member: it loses the
chat at your return and needs a new invitation.

## reaching a server through Tor

a server can have an onion address. the Mac app, the terminal app, and the
iPhone app then reach it through Tor, which is built into tnom: the server
does not see your network address, and your network provider does not see
which server you use. if Tor is blocked where you are, choose a bridge
(Snowflake, obfs4, or WebTunnel) in the Tor settings. the address decides
the path: a server with an onion address is reached only through Tor, any
other server only directly. one profile can use both kinds.

## what to keep in mind

privacy also depends on how you use tnom:

- keep invitation and device-link codes private. compare verification codes
  before relying on the identity of a contact.
- protect your password and devices, and make a backup. with no backup, a
  lost last device or a forgotten password means that the profile and its
  chats are gone. a copy of your phone in iCloud or on a computer does not
  help: it holds no tnom profile.
- the backup file and the 24 words together give full access to your chats:
  who has both can read all your messages, write as you, and put your own
  devices out of the chats, and tnom cannot stop it. keep the words on
  paper, apart from the file. with no words nobody can open the file. after
  you lose a device, make a new recovery key. when tnom has written a file
  with the new key, destroy the old files and the old words, if tnom does
  not say to keep them: they can hold more chats. a message that you delete
  later stays in the backups made before.
- remember that a server can see traffic times and which chats a connection
  accesses, so its operator can link all your chats on that server, even
  through Tor. choose an operator that you trust with this. a server that
  you reach directly also sees your network address; use a server with an
  onion address to hide it. Tor hides where you connect from, not what you
  do on the server.
- a server can delay or stop delivery. its storage is limited, so it is not
  a permanent backup of your conversations.
- deleting a message cannot erase a screenshot or a copy someone has
  already saved. encryption cannot stop a recipient from sharing text or
  protect it on a compromised, unlocked device.

tnom may interest you if you want private conversations without a public
account, separate identities for different circles, and a choice of server
operator. today it is a project to try with people who understand its
limits. setup still requires building the software from its source or help
from someone who can; there is no release to install yet.

## links and references

- [setup and usage](README.md#usage)
- [each command and option](docs/usage.md)
- [current development status](README.md#current-status)
- [planned work and known limitations](docs/backlog.md)
- [bug reports](https://github.com/crazybrake/tnom/issues)
- [detailed security limits](docs/threat-model.md)
