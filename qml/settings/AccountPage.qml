/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

pragma ComponentBehavior: Bound
import QtQuick
import Swiftify

// who is signed in: connecting, switching and disconnecting the YouTube
// Music account, the Spotify logins where they are built in, and what is
// shared with Discord.
SettingsPage {
    id: root

    /// a signed-in person's picture, name and handle
    component Person: SettingRow {
        id: person

        property url picture
        property string name
        property string detail

        Item {
            width: parent.width
            height: 52

            ArtworkImage {
                id: avatar
                anchors.verticalCenter: parent.verticalCenter
                width: 48
                height: 48
                circular: true
                source: person.picture
                placeholderSymbol: "person"
            }
            Column {
                anchors.left: avatar.right
                anchors.leftMargin: 16
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                StyledText {
                    width: parent.width
                    text: person.name
                    elide: Text.ElideRight
                    font.pixelSize: Appearance.fontSize.larger
                    font.weight: Font.DemiBold
                }
                StyledText {
                    width: parent.width
                    visible: person.detail.length > 0
                    text: person.detail
                    elide: Text.ElideRight
                    color: Appearance.colors.onSurfaceVariant
                }
            }
        }
    }

    Loader {
        width: parent.width
        active: Library.youtubeMusic
        visible: active
        sourceComponent: youtubeAccount
    }

    // the spotify logins: who is signed in, the library's and playback's
    // state, connecting them again, and logging out
    ContentSection {
        available: Session.enabled
        title: "Spotify"
        symbol: "account_circle"

        Person {
            picture: Library.profileArtworkUrl
            name: Library.profileName.length > 0 ? Library.profileName : "Spotify"
            detail: Session.libraryConnected && Session.connected ? qsTr("Library and playback connected")
                  : Session.libraryConnected ? qsTr("Library connected")
                  : Session.connected ? qsTr("Playback connected") : qsTr("Not signed in")
        }
        StatusRow {
            text: qsTr("Playback")
            note: qsTr("playing music needs a Spotify Premium login of its own, separate from the librarys")
            value: Session.connected ? qsTr("Connected") : qsTr("Not connected")
            good: Session.connected

            TextButton {
                variant: TextButton.Tonal
                symbol: "play_circle"
                text: Session.connected ? qsTr("Reconnect Playback") : qsTr("Connect Playback")
                enabled: !Session.loginInProgress
                onClicked: Session.beginPlaybackLogin()
            }
        }
        StatusRow {
            text: qsTr("Library")
            note: Session.libraryNeedsAuthorizationUpgrade
                  ? qsTr("reconnect once to let Swiftify edit playlists and save songs")
                  : qsTr("your playlists, saved songs and search come through the Spotify app whose Client ID is above.")
            value: qsTranslate("SpotifySession", Session.libraryStatus)
            good: Session.libraryConnected && !Session.libraryNeedsAuthorizationUpgrade

            OutlinedTextField {
                width: Math.min(460, parent.width)
                placeholder: qsTr("Spotify Client ID")
                text: Session.libraryClientId
                onTextEdited: Session.libraryClientId = text
            }
            TextButton {
                variant: TextButton.Tonal
                symbol: "library_music"
                text: Session.libraryConnected ? qsTr("Reconnect Library") : qsTr("Connect Library")
                enabled: Session.libraryClientId.trim().length > 0 && !Session.loginInProgress
                onClicked: Session.beginLibraryLogin()
            }
        }
        SettingRow {
            text: qsTr("Sign out")
            note: qsTr("forgets both logins on this computer, local files stay of course")

            control: TextButton {
                symbol: "logout"
                text: qsTr("Log Out")
                colBackground: Appearance.colors.error
                colBackgroundHover: Appearance.colors.errorHover
                labelColor: Appearance.colors.onError
                enabled: Session.libraryConnected || Session.connected
                onClicked: logOutDialog.open()
            }

            StyledDialog {
                id: logOutDialog
                headline: qsTr("Log Out of Spotify?")
                symbol: "logout"
                iconShape: "ghostish"
                body: qsTr("swiftify forgets your library and playback logins on this computer. you can connect again any time.")

                buttons: [
                    TextButton {
                        text: qsTr("Log Out")
                        colBackground: Appearance.colors.error
                        colBackgroundHover: Appearance.colors.errorHover
                        labelColor: Appearance.colors.onError
                        onClicked: {
                            Session.logOut()
                            logOutDialog.accept()
                        }
                    },
                    TextButton {
                        variant: TextButton.Text
                        text: qsTr("Cancel")
                        onClicked: logOutDialog.close()
                    }
                ]
            }
        }
    }

    ContentSection {
        title: "Discord Rich Presence"
        symbol: "share"

        ConfigSwitch {
            text: qsTr("Share listening activity")
            note: Settings.discordEnabled ? Discord.status
                                          : qsTr("Listening activity is private. Enable to share track, artist and progress with Discord.")
            checked: Settings.discordEnabled
            onToggledTo: (checked) => Settings.discordEnabled = checked
        }
        SettingRow {
            available: Settings.discordEnabled
            text: qsTr("Discord Application ID")
            note: discordId.text.length > 0 && !/^[0-9]{17,20}$/.test(discordId.text.trim())
                ? qsTr("Enter a valid numeric Application ID (17–20 digits).")
                : qsTr("Create an application in the Discord Developer Portal and paste its Application ID above. No token or secret is needed.")

            OutlinedTextField {
                id: discordId
                width: Math.min(460, parent.width)
                placeholder: qsTr("Discord Application ID")
                text: Settings.discordApplicationId
                onAccepted: Settings.discordApplicationId = text
                Connections {
                    target: discordId.inputItem
                    function onActiveFocusChanged() {
                        if (!discordId.inputItem.activeFocus) Settings.discordApplicationId = discordId.text
                    }
                }
            }
            TextButton {
                text: qsTr("Open Discord Developer Portal")
                variant: TextButton.Text
                symbol: "open_in_new"
                onClicked: Qt.openUrlExternally("https://discord.com/developers/applications")
            }
        }
    }

    Component {
        id: youtubeAccount

        ContentSection {
            title: qsTr("YouTube Music")
            symbol: "account_circle"

            Person {
                available: YouTubeMusic.connected && Library.profileName.length > 0
                picture: Library.profileArtworkUrl
                name: Library.profileName
                detail: Library.accountHandle
            }
            StatusRow {
                text: qsTr("Account")
                note: qsTr("Connect your account for Premium playback and your YouTube Music library.")
                value: YouTubeMusic.connected ? qsTr("Connected") : qsTr("Not signed in")
                good: YouTubeMusic.connected

                Flow {
                    width: parent.width
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: YouTubeMusic.connected ? TextButton.Tonal : TextButton.Filled
                        symbol: YouTubeMusic.connected ? "switch_account" : "login"
                        text: YouTubeMusic.connected ? qsTr("Switch account") : qsTr("Connect with Firefox")
                        enabled: YouTubeMusic.available && !YouTubeMusic.busy && !YouTubeMusic.connecting
                        onClicked: YouTubeMusic.connectAccount()
                    }
                    TextButton {
                        variant: TextButton.Text
                        symbol: "logout"
                        text: qsTr("Disconnect")
                        enabled: !YouTubeMusic.busy && !YouTubeMusic.connecting
                        visible: YouTubeMusic.canDisconnect
                        onClicked: YouTubeMusic.disconnectAccount()
                    }
                }
                StyledText {
                    width: parent.width
                    visible: !YouTubeMusic.available
                    text: qsTr("Account connection requires Firefox and a desktop keyring.")
                    wrapMode: Text.Wrap
                    font.pixelSize: Appearance.fontSize.smaller
                    color: Appearance.colors.onSurfaceVariant
                }
                StyledText {
                    width: parent.width
                    visible: YouTubeMusic.error.length > 0
                    text: YouTubeMusic.error
                    wrapMode: Text.Wrap
                    font.pixelSize: Appearance.fontSize.smaller
                    color: Appearance.colors.error
                }
            }
            SettingRow {
                available: YouTubeMusic.extensionManifestPath.length > 0
                text: qsTr("Finish connecting in Firefox")
                note: qsTr("In the Firefox window opened for Swiftify, sign in to YouTube Music. In about:debugging, choose This Firefox and Load Temporary Add-on. Copy the manifest path and select it in Firefox. Open the Swiftify add-on and paste the pairing code to approve the connection.")

                Flow {
                    width: parent.width
                    spacing: 8
                    topPadding: 4

                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "content_copy"
                        text: qsTr("Copy manifest path")
                        onClicked: YouTubeMusic.copyExtensionManifestPath()
                    }
                    TextButton {
                        variant: TextButton.Tonal
                        symbol: "content_copy"
                        text: qsTr("Copy pairing code")
                        onClicked: YouTubeMusic.copyPairingCode()
                    }
                    TextButton {
                        variant: TextButton.Text
                        text: qsTr("Cancel connection")
                        onClicked: YouTubeMusic.cancelConnection()
                    }
                }
            }
        }
    }
}
