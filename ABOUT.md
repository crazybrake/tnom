# about im

im is a private messenger for personal conversations and groups. you start
a conversation by sharing an invitation. you do not need a phone number, a
public username, or an account with a central service.

the idea is simple: your friends, your work group, and a community you
belong to do not need a shared view of your life. im gives each chat a
separate identity, so joining one conversation does not give its members a
common account identifier to find you in another.

im is still in development. it is not published or ready for everyday use
that you depend on. there is a Mac app and a terminal app for macOS and
Linux. an iPhone app is planned.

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
through a trusted channel. a voucher (it starts with `imv1:`) is made for
one person and works once. today only the terminal app accepts a voucher at
setup; the Mac app accepts a server code. enter the code when you set up im
and choose a profile password. if setup with a voucher stops because the
server did not answer, enter the same voucher again: it is not lost.

to start a personal chat:

1. create a one-time invitation and send it to your friend through another
   channel.
1. your friend accepts the invitation in im.
1. compare the verification code with your friend in person or through an
   independent channel you trust. then confirm the match in im.

an invitation lets someone join; it does not prove who they are. the
comparison helps you check that the chat belongs to the person you
intended. a display name alone is not proof, and the server cannot mark
someone as verified for you.

once connected, write and receive messages, search your conversation, and
return to saved drafts. delivery receipts distinguish a message received by
your friend's client from one accepted by the server. they do not prove
that your friend has read it.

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
the rest of the group sees.

## using im on your devices

the Mac app has a chat list, a message view, search, and controls for
invitations and groups. you can open a chat in its own window and use the
app with the keyboard. the terminal app offers the same core chat features
through typed commands.

you can link another device with a one-time code and a six-digit
comparison. it then joins your chats. this feature is still incomplete: do
not expect your old history and names to appear on the new device. device
removal and recovery are also unfinished. leaving or deleting a chat
applies to all your linked devices.

## what to keep in mind

privacy also depends on how you use im:

- keep invitation and device-link codes private. compare verification codes
  before relying on the identity of a contact.
- protect your password and devices. a complete recovery process for a lost
  password or device is not available yet.
- remember that the server can see network addresses, traffic times, and
  which chats a connection accesses. im does not currently promise network
  anonymity. Tor support is planned.
- a server can delay or stop delivery. its storage is limited, so it is not
  a permanent backup of your conversations.
- deleting a message cannot erase a screenshot or a copy someone has
  already saved. encryption cannot stop a recipient from sharing text or
  protect it on a compromised, unlocked device.

im may interest you if you want private conversations without a public
account, separate identities for different circles, and a choice of server
operator. today it is a project to try with people who understand its
limits. setup still requires building the software or help from someone who
can; there is no published release to install yet.

## links and references

- [setup and usage](README.md#usage)
- [current development status](README.md#current-status)
- [planned work and known limitations](docs/backlog.md)
- [detailed security limits](docs/threat-model.md)
