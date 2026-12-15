// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import android.os.UserManager;

import java.util.Arrays;
import java.util.HashSet;
import java.util.List;

import org.junit.Test;

/** NET-06: como propietario del dispositivo no deja crear usuarios ni perfiles sin túnel. */
public class LockdownRestrictionsTest {

    /** UserManager.DISALLOW_ADD_CLONE_PROFILE, oculta en el SDK. */
    private static final String CLONE = "no_add_clone_profile";

    @Test
    public void android8ForbidsVpnChangesTetheringUsersAndWorkProfiles() {
        assertEquals(new HashSet<>(Arrays.asList(
                        UserManager.DISALLOW_CONFIG_VPN, UserManager.DISALLOW_CONFIG_TETHERING,
                        UserManager.DISALLOW_ADD_USER, UserManager.DISALLOW_ADD_MANAGED_PROFILE)),
                new HashSet<>(Lockdown.ownerRestrictions(26)));
    }

    @Test
    public void cloneProfilesFromAndroid14AndPrivateSpaceFromAndroid15() {
        assertFalse(Lockdown.ownerRestrictions(33).contains(CLONE));
        assertTrue(Lockdown.ownerRestrictions(34).contains(CLONE));
        assertFalse(Lockdown.ownerRestrictions(34).contains(UserManager.DISALLOW_ADD_PRIVATE_PROFILE));
        List<String> v35 = Lockdown.ownerRestrictions(35);
        assertTrue(v35.contains(CLONE));
        assertTrue(v35.contains(UserManager.DISALLOW_ADD_PRIVATE_PROFILE));
        assertEquals(6, v35.size());
        assertEquals(v35, Lockdown.ownerRestrictions(37));
    }

    @Test
    public void noRestrictionIsRepeated() {
        List<String> r = Lockdown.ownerRestrictions(37);
        assertEquals(r.size(), new HashSet<>(r).size());
    }
}
