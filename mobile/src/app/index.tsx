import { useState } from 'react';
import { Pressable, StyleSheet } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { ControllerPad } from '@/components/controller-pad';
import { OnScreenKeyboard } from '@/components/on-screen-keyboard';
import { ThemedText } from '@/components/themed-text';
import { ThemedView } from '@/components/themed-view';
import { Spacing } from '@/constants/theme';

type Mode = 'controller' | 'keyboard';

export default function HomeScreen() {
  const [mode, setMode] = useState<Mode>('controller');
  const [text, setText] = useState('');

  return (
    <ThemedView style={styles.screen}>
      <SafeAreaView style={styles.safeArea}>
        <ThemedView style={styles.header}>
          <ThemedText type="title" style={styles.title}>
            Poikolioj
          </ThemedText>
          <ThemedView style={styles.modeSwitch}>
            <Pressable
              style={mode === 'controller' ? styles.modeButtonActive : styles.modeButton}
              onPress={() => setMode('controller')}
              accessibilityRole="button"
            >
              <ThemedText
                type="small"
                style={mode === 'controller' ? styles.modeButtonText : undefined}>
                Controller
              </ThemedText>
            </Pressable>
            <Pressable
              style={mode === 'keyboard' ? styles.modeButtonActive : styles.modeButton}
              onPress={() => setMode('keyboard')}
              accessibilityRole="button"
            >
              <ThemedText
                type="small"
                style={mode === 'keyboard' ? styles.modeButtonText : undefined}>
                Keyboard
              </ThemedText>
            </Pressable>
          </ThemedView>
        </ThemedView>

        {mode === 'controller' ? (
          <ControllerPad />
        ) : (
          <>
            <ThemedText style={styles.inputText}>{text}</ThemedText>
            <OnScreenKeyboard value={text} onChange={setText} />
          </>
        )}
      </SafeAreaView>
    </ThemedView>
  );
}

const styles = StyleSheet.create({
  screen: {
    flex: 1,
  },
  safeArea: {
    flex: 1,
    paddingHorizontal: Spacing.four,
  },
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingBottom: Spacing.three,
  },
  title: {
    flex: 1,
  },
  modeSwitch: {
    flexDirection: 'row',
    gap: 2,
    padding: 2,
    borderRadius: Spacing.three,
    backgroundColor: '#1c1c1e',
  },
  modeButton: {
    paddingHorizontal: Spacing.three,
    paddingVertical: Spacing.two,
    borderRadius: Spacing.two,
  },
  modeButtonActive: {
    paddingHorizontal: Spacing.three,
    paddingVertical: Spacing.two,
    borderRadius: Spacing.two,
    backgroundColor: '#3c87f7',
  },
  modeButtonText: {
    color: '#ffffff',
    fontWeight: '700',
  },
  inputText: {
    paddingBottom: Spacing.two,
  },
});
